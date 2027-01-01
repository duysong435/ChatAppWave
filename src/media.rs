//! The files of messages: kept on the device under their message's id, both
//! those to be sent and those fetched. Signing out removes them.

pub(crate) mod edit;
pub(crate) mod kept;
mod player;
#[cfg_attr(target_os = "android", path = "media/recorder_android.rs")]
#[cfg_attr(not(target_os = "android"), path = "media/recorder_none.rs")]
pub(crate) mod recorder;
pub(crate) mod round;
#[cfg_attr(target_os = "android", path = "media/video_android.rs")]
#[cfg_attr(not(target_os = "android"), path = "media/video_none.rs")]
mod system;
mod video;
pub(crate) mod webm;

use std::{collections::HashMap, fs, path::PathBuf, time::SystemTime};

use async_channel::Sender;
use nsh_core::prelude::*;

pub(crate) use video::on_thread;
pub(crate) use player::{next_speed, played, speed, toggle};

use crate::{
    secret::{self, seal},
    session,
    supabase::{
        ApiError,
        db::{Attachment, Kind},
        storage::{self, Bucket},
    },
};

/// What the server takes.
pub(crate) const MAX_BYTES: u64 = 25 * 1024 * 1024;
/// What a video may be before it is made smaller, where the app can do that. It
/// is read into the memory whole when it is picked.
pub(crate) const MAX_VIDEO_BYTES: u64 =
    if cfg!(any(target_os = "android", test)) { 100 * 1024 * 1024 } else { MAX_BYTES };
/// Videos under this size, or with fewer bits a second, are sent as they are.
const SHRINK_FROM: f64 = 2.0 * 1024.0 * 1024.0;
const SHRINK_BITS: f64 = 3_500_000.0;
/// Videos up to this size are fetched when they are seen, larger ones when
/// they are played.
const VIDEO_AT_ONCE: f64 = 5.0 * 1024.0 * 1024.0;
/// Files fetched at the same time.
const FETCHERS: usize = 3;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum File {
    Loading,
    /// At this path.
    Here(String),
    Failed,
}

#[derive(Clone, Default)]
struct Files {
    /// By message id.
    known: HashMap<String, File>,
    /// The pictures of videos, by message id; `None`: none can be made.
    posters: HashMap<String, Option<String>>,
    wanted: Option<Sender<Attachment>>,
    /// The message whose video is being made smaller.
    shrinking: Option<String>,
}

fn files() -> Signal<Files> {
    global::<Files>()
}

fn folder() -> Option<PathBuf> {
    data_dir().map(|dir| dir.join("media"))
}

fn path(id: &str) -> Option<PathBuf> {
    // An id from the server names a file only if it is an id.
    uuid::Uuid::parse_str(id).ok()?;
    folder().map(|folder| folder.join(id))
}

/// The state of a message's file (tracked where it is read).
pub(crate) fn file(attachment: &Attachment) -> File {
    let id = attachment.message_id();
    files().with(|files| files.known.get(id).cloned()).unwrap_or(File::Loading)
}

/// Has a message's file fetched, if it is not here.
pub(crate) fn want(attachment: &Attachment) {
    let id = attachment.message_id();
    if files().with_untracked(|files| matches!(files.known.get(id), Some(File::Loading | File::Here(_)))) {
        return;
    }
    if let Some(path) = path(id).filter(|path| path.exists()) {
        // Kept by a version that did not see to it.
        if attachment.is_round() {
            webm::mend(&path);
        }
        set(id, File::Here(path.to_string_lossy().into_owned()));
        return;
    }
    let wanted = files().with_untracked(|files| files.wanted.clone());
    if let Some(wanted) = wanted {
        set(id, File::Loading);
        let _ = wanted.try_send(attachment.clone());
    }
}

/// Has a video that is seen fetched, unless it is a large one.
pub(crate) fn want_seen(video: &Attachment) {
    if video.size <= VIDEO_AT_ONCE || path(video.message_id()).is_some_and(|path| path.exists()) {
        want(video);
    }
}

/// Whether somebody asked for a message's file (tracked where it is read).
pub(crate) fn asked(attachment: &Attachment) -> bool {
    files().with(|files| files.known.contains_key(attachment.message_id()))
}

/// The picture of a video, once it is here (tracked where it is read).
pub(crate) fn poster(video: &Attachment) -> Option<String> {
    files().with(|files| files.posters.get(video.message_id()).cloned()).flatten()
}

/// Has the picture of a video that is here made, once.
pub(crate) async fn make_poster(video: Attachment) {
    let id = video.message_id();
    let File::Here(file) = untracked(|| file(&video)) else {
        return;
    };
    if files().with_untracked(|files| files.posters.contains_key(id)) {
        return;
    }
    files().update(|files| {
        files.posters.insert(id.to_owned(), None);
    });
    let made = video::poster(file.into()).await.map(|path| path.to_string_lossy().into_owned());
    files().update(|files| {
        files.posters.insert(id.to_owned(), made);
    });
}

/// `attachment` with what its video is, when it is one not yet looked at.
pub(crate) async fn looked_at(attachment: &Attachment) -> Option<Attachment> {
    if attachment.kind != Kind::File || !attachment.mime.starts_with("video/") || attachment.width.is_some() {
        return None;
    }
    let clip = video::probe(path(attachment.message_id())?).await?;
    Some(Attachment {
        width: Some(clip.width),
        height: Some(clip.height),
        duration: Some(clip.seconds),
        ..attachment.clone()
    })
}

/// `attachment` with its video made smaller; `None`: it is sent as it is. Takes
/// long, for a long video.
pub(crate) async fn shrunk(attachment: &Attachment) -> Option<Attachment> {
    let seconds = attachment.duration.filter(|seconds| *seconds > 0.0)?;
    let worth = attachment.is_video()
        && attachment.size >= SHRINK_FROM
        && (attachment.size * 8.0 / seconds > SHRINK_BITS || is_too_large(attachment));
    if !worth {
        return None;
    }
    let id = attachment.message_id();
    let path = path(id)?;
    // Removed by the next start, if this one stops halfway.
    let part = path.with_extension("part");
    files().update(|files| files.shrinking = Some(id.to_owned()));
    let made = video::shrink(path.clone(), part.clone(), MAX_BYTES).await;
    files().update(|files| files.shrinking = None);
    #[allow(clippy::cast_precision_loss)]
    let size = fs::metadata(&part).map_or(0.0, |about| about.len() as f64);
    // Without its video the message was given up meanwhile.
    let better = made && size > 0.0 && size < attachment.size * 0.9 && path.exists();
    if !better || fs::rename(&part, &path).is_err() {
        let _ = fs::remove_file(part);
        return None;
    }
    let name = attachment.name.rsplit_once('.').map_or(&*attachment.name, |(name, _)| name);
    Some(Attachment { size, mime: "video/mp4".to_owned(), name: format!("{name}.mp4"), ..attachment.clone() })
}

/// Whether the video of this message is being made smaller (tracked).
pub(crate) fn shrinking(id: &str) -> bool {
    files().with(|files| files.shrinking.as_deref() == Some(id))
}

/// Whether the server would refuse it.
pub(crate) fn is_too_large(attachment: &Attachment) -> bool {
    #[allow(clippy::cast_precision_loss)]
    let most = if attachment.key.is_some() { MAX_BYTES - seal::OVERHEAD as u64 } else { MAX_BYTES } as f64;
    attachment.size > most
}

/// How large a file with this name may be when it is picked.
pub(crate) fn most_bytes(name: &str) -> u64 {
    if video_type(name).is_some() { MAX_VIDEO_BYTES } else { MAX_BYTES }
}

fn set(id: &str, file: File) {
    files().update(|files| {
        files.known.insert(id.to_owned(), file);
    });
}

/// Where the file of a message about to be written goes.
pub(crate) fn place(id: &str) -> Option<PathBuf> {
    let path = path(id)?;
    fs::create_dir_all(path.parent()?).ok()?;
    Some(path)
}

/// Makes a round video that was just recorded one that every phone plays.
pub(crate) fn mend(id: &str) {
    if let Some(path) = path(id) {
        webm::mend(&path);
    }
}

/// The bytes of a file that is here; 0 for one that is not.
pub(crate) fn size(id: &str) -> u64 {
    path(id).and_then(|path| fs::metadata(path).ok()).map_or(0, |about| about.len())
}

/// Keeps a file; whole or not at all.
pub(crate) fn keep(id: &str, bytes: &[u8]) -> bool {
    let Some(path) = place(id) else {
        return false;
    };
    let part = path.with_extension("part");
    let kept = fs::write(&part, bytes).and_then(|()| fs::rename(&part, &path));
    if let Err(error) = kept {
        log::error!("a file could not be kept: {error}");
        let _ = fs::remove_file(part);
        return false;
    }
    set(id, File::Here(path.to_string_lossy().into_owned()));
    true
}

/// Keeps the file of `from`, if it is here, for `to` too.
pub(crate) fn duplicate(from: &str, to: &str) {
    if let (Some(from), Some(place)) = (path(from), place(to))
        && fs::copy(from, &place).is_ok()
    {
        set(to, File::Here(place.to_string_lossy().into_owned()));
    }
}

/// Tries again what could not be fetched.
pub(crate) fn want_again(attachment: &Attachment) {
    if files().with_untracked(|files| files.known.get(attachment.message_id()) == Some(&File::Failed)) {
        want(attachment);
    }
}

/// The message is taken back, given up, or needs its file no more.
pub(crate) fn forget(id: &str) {
    files().update(|files| {
        files.known.remove(id);
        files.posters.remove(id);
    });
    discard(id);
}

/// Removes a file that no message has.
pub(crate) fn discard(id: &str) {
    if let Some(path) = path(id) {
        let _ = fs::remove_file(video::poster_of(&path));
        let _ = fs::remove_file(path);
    }
}

/// Pauses what is playing: something else is about to be heard or recorded.
pub(crate) fn quiet() {
    player::pause();
    round::pause();
}

/// Everything goes: the user signed out.
pub(crate) fn clear() {
    edit::reset();
    round::reset();
    files().set(Files::default());
    if let Some(folder) = folder().filter(|folder| folder.exists())
        && let Err(error) = fs::remove_dir_all(folder)
    {
        log::error!("files were left on the device: {error}");
    }
}

/// Uploads the file of a message about to be sent. Again is fine: the server
/// says that it has it.
pub(crate) async fn upload(token: &str, attachment: &Attachment) -> Result<(), ApiError> {
    let bytes = path(attachment.message_id()).and_then(|path| fs::read(path).ok());
    let Some(bytes) = bytes else {
        return Err(ApiError::Missing);
    };
    let Some(key) = &attachment.key else {
        return storage::upload(token, Bucket::Media, &attachment.path, &attachment.mime, bytes).await;
    };
    let sealed = seal::seal_file(key, attachment.message_id(), bytes).ok_or(ApiError::Missing)?;
    storage::upload(token, Bucket::Media, &attachment.path, "application/octet-stream", sealed).await
}

/// Opens a file with the app the system has for it: the browser fetches it
/// from an address that ends in minutes.
pub(crate) async fn open(attachment: &Attachment) -> Result<(), ApiError> {
    let url = storage::sign(&session::token().await?, &attachment.path, &attachment.name).await?;
    drop(open_url(&url));
    Ok(())
}

/// The bytes of a message's file: those here, or fetched.
pub(crate) async fn bytes(attachment: &Attachment) -> Result<Vec<u8>, ApiError> {
    if let Some(bytes) = path(attachment.message_id()).and_then(|path| fs::read(path).ok()) {
        return Ok(bytes);
    }
    fetch(attachment).await
}

async fn fetch(attachment: &Attachment) -> Result<Vec<u8>, ApiError> {
    let bytes = storage::download(&session::token().await?, &attachment.path).await?;
    match &attachment.key {
        Some(key) => seal::open_file(key, attachment.message_id(), bytes).ok_or(ApiError::Missing),
        None => Ok(bytes),
    }
}

/// Fetches files and plays voice messages while its owner lives.
pub(crate) fn run() {
    let (sender, wanted) = async_channel::unbounded::<Attachment>();
    files().update(|files| files.wanted = Some(sender));
    for _ in 0..FETCHERS {
        let wanted = wanted.clone();
        spawn(async move {
            while let Ok(attachment) = wanted.recv().await {
                fetch_one(&attachment).await;
            }
        });
    }
    player::run();
}

async fn fetch_one(attachment: &Attachment) {
    let id = attachment.message_id();
    let fetched = fetch(attachment).await;
    if !session::signed_in() {
        return;
    }
    let kept = match fetched {
        // Sent by a version that did not see to it.
        Ok(bytes) if attachment.is_round() => keep(id, &webm::mended(&bytes).unwrap_or(bytes)),
        Ok(bytes) => keep(id, &bytes),
        Err(error) => {
            log::warn!("a file was not fetched: {error:?}");
            false
        }
    };
    if !kept {
        set(id, File::Failed);
    }
}

/// Removes the oldest files over the limit, and what a stop left halfway.
/// `unsent` are the messages whose files are nowhere else.
pub(crate) fn trim(unsent: &[String]) {
    let Some(entries) = folder().and_then(|folder| fs::read_dir(folder).ok()) else {
        return;
    };
    let mut kept: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if unsent.contains(&name) {
            continue;
        }
        let Ok(about) = entry.metadata() else {
            continue;
        };
        if name.ends_with(".part") {
            let _ = fs::remove_file(entry.path());
        } else {
            kept.push((about.modified().unwrap_or(SystemTime::UNIX_EPOCH), about.len(), entry.path()));
        }
    }
    kept.sort_unstable_by_key(|(at, ..)| std::cmp::Reverse(*at));
    let (most, mut total) = (kept::limit() * 1024 * 1024, 0);
    for (_, bytes, path) in kept {
        total += bytes;
        if total > most {
            let _ = fs::remove_file(path);
        }
    }
}

/// The type of a video, from its name: its first bytes look like a picture's
/// to `mime_for_file`, as those of an iPhone's photos begin the same.
pub(crate) fn video_type(name: &str) -> Option<&'static str> {
    Some(match name.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "3gp" => "video/3gpp",
        "mkv" => "video/x-matroska",
        _ => return None,
    })
}

/// A new file for a message: what the server is told of it.
pub(crate) fn describe(conversation: &str, id: &str, kind: Kind, name: &str, mime: &str, size: u64) -> Attachment {
    #[allow(clippy::cast_precision_loss)]
    let size = size as f64;
    let name = match name.trim() {
        "" => "file",
        name => name,
    };
    Attachment {
        kind,
        path: format!("{conversation}/{id}"),
        // The end holds the extension.
        name: name.chars().rev().take(200).collect::<Vec<_>>().into_iter().rev().collect(),
        size,
        mime: if mime.is_empty() { "application/octet-stream".to_owned() } else { mime.to_owned() },
        width: None,
        height: None,
        duration: None,
        // Made once: what was uploaded by an attempt that failed stays good.
        key: untracked(|| secret::is(conversation)).then(seal::file_key).flatten(),
    }
}
