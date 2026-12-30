//! The pictures of the store's stickers: fetched when they are to show, and
//! kept on the device. Signing out removes them.

use std::{collections::HashMap, fs, path::PathBuf, time::SystemTime};

use async_channel::Sender;
use nsh_base::theme;
use nsh_core::prelude::*;

use super::{Pack, basic, shelf};
use crate::{media::File, session, supabase::storage};

/// Pictures fetched at the same time.
const FETCHERS: usize = 4;
/// Of the packs the user does not keep; those fetched longest ago go first.
const OTHERS_BYTES: u64 = 30 * 1024 * 1024;

#[derive(Clone, Default)]
struct Pictures {
    known: HashMap<String, File>,
    wanted: Option<Sender<String>>,
}

fn pictures() -> Signal<Pictures> {
    global::<Pictures>()
}

/// As the database checks it, so it is safe in a path too.
pub(super) fn is_name(id: &str) -> bool {
    (1..=36).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn folder() -> Option<PathBuf> {
    data_dir().map(|dir| dir.join("stickers"))
}

fn path(id: &str) -> Option<PathBuf> {
    folder().filter(|_| is_name(id)).map(|folder| folder.join(id))
}

fn set(id: &str, file: File) {
    pictures().update(|pictures| {
        pictures.known.insert(id.to_owned(), file);
    });
}

/// Whether its picture shows, or may yet (tracked).
pub(crate) fn shows(id: &str) -> bool {
    basic::picture(id).is_some()
        || is_name(id) && pictures().with(|pictures| pictures.known.get(id) != Some(&File::Failed))
}

/// How many of a pack's pictures are here, and whether some could not be
/// fetched (tracked).
pub(crate) fn here(pack: &Pack) -> (usize, bool) {
    pictures().with(|pictures| {
        pack.stickers.iter().fold((0, false), |(here, failed), sticker| match pictures.known.get(&sticker.id) {
            Some(File::Here(_)) => (here + 1, failed),
            // The app brings some itself.
            _ if basic::picture(&sticker.id).is_some() => (here + 1, failed),
            Some(File::Failed) => (here, true),
            _ => (here, failed),
        })
    })
}

/// Has a picture fetched, if it is not here; again, if that failed before.
pub(crate) fn want(id: &str) {
    let known = pictures().with_untracked(|pictures| pictures.known.get(id).cloned());
    if matches!(known, Some(File::Loading | File::Here(_))) || !is_name(id) || basic::picture(id).is_some() {
        return;
    }
    if let Some(path) = path(id).filter(|path| path.exists()) {
        set(id, File::Here(path.to_string_lossy().into_owned()));
        return;
    }
    if let Some(wanted) = pictures().with_untracked(|pictures| pictures.wanted.clone()) {
        set(id, File::Loading);
        let _ = wanted.try_send(id.to_owned());
    }
}

pub(crate) fn want_all(pack: &Pack) {
    for sticker in &pack.stickers {
        want(&sticker.id);
    }
}

/// Keeps a picture; whole or not at all.
pub(crate) fn keep(id: &str, bytes: &[u8]) -> bool {
    let Some(path) = path(id) else {
        return false;
    };
    let part = path.with_extension("part");
    let folder = path.parent().map_or(Ok(()), fs::create_dir_all);
    if let Err(error) = folder.and_then(|()| fs::write(&part, bytes)).and_then(|()| fs::rename(&part, &path)) {
        log::error!("the picture of a sticker could not be kept: {error}");
        let _ = fs::remove_file(part);
        return false;
    }
    set(id, File::Here(path.to_string_lossy().into_owned()));
    true
}

/// A sticker, `side` wide; a quiet ground until its picture is here.
pub(crate) fn picture(id: &str, side: f32) -> impl IntoElement + use<> {
    if let Some(bundled) = basic::picture(id) {
        return image(bundled).size(px(side)).into_element();
    }
    want(id);
    let id = id.to_owned();
    let path = computed(move || {
        pictures().with(|pictures| match pictures.known.get(&id) {
            Some(File::Here(path)) => Some(path.clone()),
            _ => None,
        })
    });
    view()
        .size(px(side))
        .rounded(px(side * 0.3))
        .bg(move || if path.with(Option::is_some) { AdaptiveColor::TRANSPARENT } else { theme().accent })
        .child(when(
            move || path.with(Option::is_some),
            move || image(move || path.get().unwrap_or_default()).size(px(side)),
        ))
        .into_element()
}

/// Fetches pictures while its owner lives.
pub(crate) fn run() {
    trim();
    let (sender, wanted) = async_channel::unbounded::<String>();
    pictures().update(|pictures| pictures.wanted = Some(sender));
    for _ in 0..FETCHERS {
        let wanted = wanted.clone();
        spawn(async move {
            while let Ok(id) = wanted.recv().await {
                let fetched = storage::sticker(&id).await;
                if !session::signed_in() {
                    return;
                }
                let kept = match fetched {
                    Ok(bytes) => keep(&id, &bytes),
                    Err(error) => {
                        log::warn!("the picture of a sticker was not fetched: {error:?}");
                        false
                    }
                };
                if !kept {
                    set(&id, File::Failed);
                }
            }
        });
    }
}

/// Removes pictures that only passed by, and what a stop left halfway.
fn trim() {
    let Some(entries) = folder().and_then(|folder| fs::read_dir(folder).ok()) else {
        return;
    };
    let mut others: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".part") {
            let _ = fs::remove_file(entry.path());
        } else if !untracked(|| shelf::holds(&name))
            && let Ok(about) = entry.metadata()
        {
            others.push((about.modified().unwrap_or(SystemTime::UNIX_EPOCH), about.len(), entry.path()));
        }
    }
    others.sort_unstable_by_key(|(at, ..)| std::cmp::Reverse(*at));
    let mut total = 0;
    for (_, bytes, path) in others {
        total += bytes;
        if total > OTHERS_BYTES {
            let _ = fs::remove_file(path);
        }
    }
}

/// The user signed out.
pub(super) fn clear() {
    pictures().set(Pictures::default());
    if let Some(folder) = folder().filter(|folder| folder.exists())
        && let Err(error) = fs::remove_dir_all(folder)
    {
        log::error!("pictures of stickers were left on the device: {error}");
    }
}
