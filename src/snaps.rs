//! Snaps ("Ảnh nhanh"): pictures taken on the spot and sent to friends, whose
//! home screens show the latest in Wave's widget. The list is not kept on the
//! device, but for its pictures.

#[cfg(all(target_os = "android", not(test)))]
#[path = "snaps/android.rs"]
mod platform;
#[cfg(any(not(target_os = "android"), test))]
#[path = "snaps/none.rs"]
mod platform;

use chrono::DateTime;
use nsh_core::prelude::*;

use crate::{
    media::{self, File},
    people, push, session,
    supabase::{
        ApiError,
        posts::Picture,
        snaps::{self as server, PAGE, Snap, Viewer},
        storage::{self, Bucket},
    },
};

pub(crate) const MAX_LENGTH: u32 = 100;

/// The latest first; `None` until the server was asked.
#[derive(Clone, Default)]
struct Snaps {
    list: Option<Vec<Snap>>,
    /// Whether there are older ones on the server.
    more: bool,
}

fn state() -> Signal<Snaps> {
    global::<Snaps>()
}

/// The one that a press on the widget asked for, until the page shows it.
#[derive(Clone, Default)]
struct Asked(Option<String>);

/// Has the page show this one, once it is known.
pub(crate) fn ask_for(id: &str) {
    global::<Asked>().set(Asked(Some(id.to_owned()).filter(|id| !id.is_empty())));
}

/// Whether the one asked for is not among those that are loaded (tracked).
pub(crate) fn asked_is_unknown() -> bool {
    global::<Asked>().get().0.is_some_and(|id| one(&id).is_none())
}

/// Where the one asked for is, once (tracked).
pub(crate) fn take_asked() -> Option<usize> {
    let id = global::<Asked>().get().0?;
    let at = state().with(|snaps| snaps.list.as_ref()?.iter().position(|one| one.id == id))?;
    ask_for("");
    Some(at)
}

/// When the latest was sent of those the user put away from beside the
/// conversations.
#[derive(Clone, Default)]
struct Away(Option<String>);

/// Until there is a newer one, or the app is started again.
pub(crate) fn put_away() {
    let latest = untracked(|| from_friends(1)).pop().map(|one| one.created_at);
    global::<Away>().set(Away(latest));
}

/// The latest of the user's friends, unless they were put away.
pub(crate) fn beside_chats(most: usize) -> Vec<Snap> {
    let time = |at: &str| DateTime::parse_from_rfc3339(at).ok();
    let latest = from_friends(most);
    let newer = global::<Away>().get().0.is_none_or(|away| latest.first().is_some_and(|one| time(&one.created_at) > time(&away)));
    if newer { latest } else { Vec::new() }
}

/// The latest first.
pub(crate) fn from_friends(most: usize) -> Vec<Snap> {
    let me = session::user_id();
    state().with(|snaps| snaps.list.iter().flatten().filter(|one| one.author_id != me).take(most).cloned().collect())
}

pub(crate) fn reset() {
    ask_for("");
    global::<Away>().set(Away::default());
    state().set(Snaps::default());
    platform::clear();
}

pub(crate) fn loaded() -> bool {
    state().with(|snaps| snaps.list.is_some())
}

pub(crate) fn count() -> usize {
    state().with(|snaps| snaps.list.as_ref().map_or(0, Vec::len))
}

pub(crate) fn ids() -> Vec<String> {
    state().with(|snaps| snaps.list.iter().flatten().map(|one| one.id.clone()).collect())
}

pub(crate) fn at(index: usize) -> Option<Snap> {
    state().with(|snaps| snaps.list.as_ref()?.get(index).cloned())
}

pub(crate) fn one(id: &str) -> Option<Snap> {
    state().with(|snaps| snaps.list.as_ref()?.iter().find(|one| one.id == id).cloned())
}

/// How many wait for the user, of those that are loaded.
pub(crate) fn unseen() -> usize {
    state().with(|snaps| snaps.list.iter().flatten().filter(|one| !one.seen).count())
}

/// By the name the user gave its author, if they did (tracked).
pub(crate) fn author(one: &Snap) -> String {
    people::nickname(&one.author_id).unwrap_or_else(|| one.author_name.clone())
}

/// Fetches the latest. The older ones that were loaded stay.
pub(crate) async fn refresh() -> Result<(), ApiError> {
    let mut latest = server::list(&session::token().await?, None).await?;
    if !session::signed_in() {
        return Ok(());
    }
    learn_faces(&latest);
    let me = untracked(session::user_id);
    if let Some(one) = latest.iter().find(|one| one.author_id != me) {
        media::want_again(&one.file());
    }
    state().update(|snaps| {
        // Seen since the server was asked.
        for one in snaps.list.iter().flatten().filter(|one| one.seen) {
            latest.iter_mut().filter(|new| new.id == one.id).for_each(|new| new.seen = true);
        }
        let time = |one: &Snap| DateTime::parse_from_rfc3339(&one.created_at).ok();
        match latest.last().filter(|_| latest.len() >= PAGE) {
            Some(last) => {
                let end = time(last);
                let old = snaps.list.take().unwrap_or_default();
                // Otherwise some between them may be missing.
                let joined = old.first().is_some_and(|first| latest.iter().any(|one| one.id == first.id));
                snaps.more |= !joined;
                latest.extend(old.into_iter().filter(|one| joined && time(one) < end));
            }
            None => snaps.more = false,
        }
        snaps.list = Some(latest);
    });
    Ok(())
}

pub(crate) async fn load_older() -> Result<(), ApiError> {
    let last = state().with_untracked(|snaps| snaps.list.as_ref()?.last().cloned().filter(|_| snaps.more));
    let Some(last) = last else {
        return Ok(());
    };
    let older = server::list(&session::token().await?, Some(&last)).await?;
    learn_faces(&older);
    state().update(|snaps| {
        // Not after another load, or signing out.
        if let Some(list) = snaps.list.as_mut().filter(|list| list.last().is_some_and(|one| one.id == last.id)) {
            snaps.more = older.len() >= PAGE;
            list.extend(older);
        }
    });
    Ok(())
}

fn learn_faces(of: &[Snap]) {
    people::learn_pictures(of.iter().map(|one| (one.author_id.clone(), one.author_picture.clone())));
}

fn change(id: &str, change: impl FnOnce(&mut Snap)) {
    state().update(|snaps| {
        if let Some(one) = snaps.list.iter_mut().flatten().find(|one| one.id == id) {
            change(one);
        }
    });
}

fn remove(id: &str) {
    state().update(|snaps| {
        if let Some(list) = &mut snaps.list {
            list.retain(|one| one.id != id);
        }
    });
    media::forget(id);
}

/// The user looks at one: its author is told once.
pub(crate) fn see(id: &str) {
    if untracked(|| one(id)).is_none_or(|one| one.seen) {
        return;
    }
    change(id, |one| one.seen = true);
    push::dismiss(id);
    let id = id.to_owned();
    // The page may close before the answer is here.
    Owner::detached().run(|| {
        spawn(async move {
            match async { server::see(&session::token().await?, &id).await }.await {
                // Deleted, or its author is no friend any more.
                Err(error) if error.is("CW005") => remove(&id),
                Err(error) => log::warn!("that a snap was seen is not known: {error:?}"),
                Ok(()) => {}
            }
        });
    });
}

/// The same once more takes it back.
pub(crate) async fn react(id: &str, reaction: &str) -> Result<(), ApiError> {
    let Some(before) = untracked(|| one(id)).map(|one| one.reaction) else {
        return Ok(());
    };
    let now = Some(reaction.to_owned()).filter(|now| before.as_ref() != Some(now));
    change(id, |one| one.reaction.clone_from(&now));
    let told = async { server::react(&session::token().await?, id, now.as_deref()).await }.await;
    if told.is_err() {
        change(id, |one| one.reaction = before);
    }
    told
}

/// Sends the picture kept under its id. After a failure the same call goes on:
/// what the server has already stays.
pub(crate) async fn publish(picture: &Picture, body: &str, to: Option<&[String]>) -> Result<(), ApiError> {
    media::upload(&session::token().await?, &picture.file(&session::user_id())).await?;
    server::create(&session::token().await?, picture, body, to).await?;
    // It is there: that the list could not be loaded is no reason to try again.
    if let Err(error) = refresh().await {
        log::warn!("the snaps are not up to date: {error:?}");
    }
    Ok(())
}

pub(crate) async fn viewers(id: &str) -> Result<Vec<Viewer>, ApiError> {
    server::viewers(&session::token().await?, id).await
}

/// Deletes one of the user's, and its picture.
pub(crate) async fn delete(one: &Snap) -> Result<(), ApiError> {
    let token = session::token().await?;
    match server::delete(&token, &one.id).await {
        // Another device did it.
        Err(error) if error.is("CW005") => {}
        other => other?,
    }
    // The server names one that stays as lost, a day later.
    if let Err(error) = storage::delete(&token, Bucket::Media, &[one.file().path]).await {
        log::warn!("the picture of a snap stays for now: {error:?}");
    }
    remove(&one.id);
    Ok(())
}

// --- The widget -------------------------------------------------------------

/// What the widget says of a snap. `path`: its picture on the device.
pub(crate) struct Shown {
    pub(crate) id: String,
    pub(crate) path: String,
    pub(crate) name: String,
    pub(crate) body: String,
    /// In milliseconds since 1970.
    pub(crate) at: i64,
}

/// Whether the launcher lets the app offer its widget.
pub(crate) fn can_add_widget() -> bool {
    platform::can_add()
}

/// The launcher asks the user where it goes.
pub(crate) fn add_widget() {
    platform::add();
}

/// Keeps the widget at the latest that a friend sent, while its owner lives:
/// what a push brought may be deleted meanwhile, or never have come.
pub(crate) fn run() {
    let latest = computed(|| {
        let me = session::user_id();
        state().with(|snaps| Some(snaps.list.as_ref()?.iter().find(|one| one.author_id != me).cloned()))
    });
    effect(move || {
        // Not known yet.
        let Some(latest) = latest.get() else {
            return;
        };
        let Some(one) = latest.filter(|_| !push::hides()) else {
            platform::clear();
            return;
        };
        let file = one.file();
        // One that failed waits for the next refresh: asked for from here, it would
        // be asked for without end.
        if media::file(&file) != File::Failed {
            media::want(&file);
        }
        if let File::Here(path) = media::file(&file) {
            platform::show(&Shown {
                path,
                name: author(&one),
                at: DateTime::parse_from_rfc3339(&one.created_at).map_or(0, |at| at.timestamp_millis()),
                id: one.id,
                body: one.body,
            });
        }
    });
}
