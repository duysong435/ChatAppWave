//! Snaps ("Ảnh nhanh"): pictures taken on the spot and sent to friends, whose
//! home screens show the latest in Wave's widget. A friend sees one once, within 24
//! hours: it is gone when the page that showed it closes. The list is not kept on the device,
//! but for its pictures.

#[cfg(all(target_os = "android", not(test)))]
#[path = "snaps/android.rs"]
mod platform;
#[cfg(any(not(target_os = "android"), test))]
#[path = "snaps/none.rs"]
mod platform;

pub(crate) mod leaving;

use std::{collections::BTreeSet, time::Duration};

use chrono::{DateTime, TimeDelta, Utc};
use nsh_core::{prelude::*, storage::Storage};

use crate::{
    media::{self, File},
    people, push, session,
    supabase::{
        ApiError,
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
    let at = state().with(|snaps| in_order(snaps).position(|one| one.id == id))?;
    ask_for("");
    Some(at)
}

/// What the page that takes one begins with, but for an empty one.
#[derive(Clone)]
pub(crate) enum Start {
    /// For this friend only, who sent one.
    Answer(String),
    /// One that was taken back.
    Back(leaving::Leaving),
}

#[derive(Clone, Default)]
struct Starts(Option<Start>);

/// To be followed by opening that page. One that is open already takes it too.
pub(crate) fn start_with(start: Start) {
    global::<Starts>().set(Starts(Some(start)));
}

/// Once (tracked).
pub(crate) fn take_start() -> Option<Start> {
    let start = global::<Starts>().get().0;
    if start.is_some() {
        global::<Starts>().set(Starts::default());
    }
    start
}

const AUDIENCE: &str = "snaps:audience";

/// Who got the last one; nobody: all friends.
pub(crate) fn last_audience() -> BTreeSet<String> {
    Storage::get_item(AUDIENCE).and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

pub(crate) fn keep_audience(chosen: &BTreeSet<String>) {
    let kept = serde_json::to_string(chosen).is_ok_and(|text| Storage::set_item(AUDIENCE, text).is_ok());
    if !kept {
        log::warn!("who gets the snaps could not be kept");
    }
}

/// Keeps others from taking the screen while `on`, as what shows is seen once.
pub(crate) fn guard(on: bool) {
    platform::guard(on);
}

/// When the latest was sent of those the user put away from beside the
/// conversations.
#[derive(Clone, Default)]
struct Away(Option<Option<String>>);

/// When the latest was sent of those that wait.
pub(crate) fn latest_waiting() -> Option<String> {
    untracked(|| from_friends(1)).pop().map(|one| one.created_at)
}

/// Until there is one newer than `latest`, the user brings them back, or the app is
/// started again.
pub(crate) fn put_away(latest: Option<String>) {
    global::<Away>().set(Away(Some(latest)));
}

pub(crate) fn bring_back() {
    global::<Away>().set(Away::default());
}

/// The latest of the user's friends, unless they were put away.
pub(crate) fn beside_chats(most: usize) -> Option<Vec<Snap>> {
    let time = |at: &str| DateTime::parse_from_rfc3339(at).ok();
    let latest = from_friends(most);
    let newest = latest.first().and_then(|one| time(&one.created_at));
    let newer = global::<Away>().get().0.is_none_or(|away| newest > away.as_deref().and_then(time));
    newer.then_some(latest)
}

/// Those that wait for the user, the latest first.
pub(crate) fn from_friends(most: usize) -> Vec<Snap> {
    let me = session::user_id();
    let waits = |one: &&Snap| one.author_id != me && !one.seen;
    state().with(|snaps| snaps.list.iter().flatten().filter(waits).take(most).cloned().collect())
}

/// Those that were seen and are no more. The server may not know it yet.
#[derive(Clone, Default)]
struct Gone(BTreeSet<String>);

/// The page that showed them closed: those that were seen are gone.
pub(crate) fn close() {
    let me = untracked(session::user_id);
    let over = |one: &Snap| one.seen && one.author_id != me;
    let ids: Vec<_> = state().with_untracked(|snaps| {
        snaps.list.iter().flatten().filter(|one| over(one)).map(|one| one.id.clone()).collect()
    });
    if ids.is_empty() {
        return;
    }
    state().update(|snaps| {
        if let Some(list) = &mut snaps.list {
            list.retain(|one| !over(one));
        }
    });
    ids.iter().for_each(|id| media::forget(id));
    global::<Gone>().update(|gone| gone.0.extend(ids));
}

/// Leaves out what the user is done with. What is still in the list is on the
/// page that is open.
fn without_gone(fetched: Vec<Snap>) -> Vec<Snap> {
    let me = untracked(session::user_id);
    let (known, gone) = (untracked(ids), global::<Gone>().get_untracked().0);
    let (over, rest): (Vec<_>, Vec<_>) = fetched.into_iter().partition(|one| {
        one.author_id != me && (gone.contains(&one.id) || (one.seen && !known.contains(&one.id)))
    });
    for one in over {
        if !one.seen {
            // It was not told the first time.
            tell_seen(one.id.clone());
        }
        media::forget(&one.id);
    }
    rest
}

pub(crate) fn reset() {
    ask_for("");
    global::<Starts>().set(Starts::default());
    Storage::remove_item(AUDIENCE);
    leaving::reset();
    global::<Away>().set(Away::default());
    global::<Gone>().set(Gone::default());
    state().set(Snaps::default());
    platform::clear();
}

pub(crate) fn loaded() -> bool {
    state().with(|snaps| snaps.list.is_some())
}

pub(crate) fn count() -> usize {
    state().with(|snaps| snaps.list.as_ref().map_or(0, Vec::len))
}

/// As the page shows them: those of friends, then the user's own.
fn in_order(snaps: &Snaps) -> impl Iterator<Item = &Snap> {
    let me = session::user_id();
    let is_mine = move |one: &&Snap| one.author_id == me;
    let list = snaps.list.iter().flatten();
    list.clone().filter({
        let is_mine = is_mine.clone();
        move |one| !is_mine(one)
    }).chain(list.filter(is_mine))
}

pub(crate) fn ids() -> Vec<String> {
    state().with(|snaps| in_order(snaps).map(|one| one.id.clone()).collect())
}

pub(crate) fn at(index: usize) -> Option<Snap> {
    state().with(|snaps| in_order(snaps).nth(index).cloned())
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

/// The name of who sent one of those that are loaded (tracked).
pub(crate) fn author_named(user: &str) -> Option<String> {
    let one = state().with(|snaps| snaps.list.iter().flatten().find(|one| one.author_id == user).cloned())?;
    Some(author(&one))
}

/// Fetches the latest. The older ones that were loaded stay.
pub(crate) async fn refresh() -> Result<(), ApiError> {
    let fetched = server::list(&session::token().await?, None).await?;
    if !session::signed_in() {
        return Ok(());
    }
    learn_faces(&fetched);
    let last = fetched.last().filter(|_| fetched.len() >= PAGE).cloned();
    let found: BTreeSet<_> = fetched.iter().map(|one| one.id.clone()).collect();
    let mut latest = without_gone(fetched);
    let me = untracked(session::user_id);
    if let Some(one) = latest.iter().find(|one| one.author_id != me && !one.seen) {
        media::want_again(&one.file());
    }
    state().update(|snaps| {
        // Seen since the server was asked.
        for one in snaps.list.iter().flatten().filter(|one| one.seen) {
            latest.iter_mut().filter(|new| new.id == one.id).for_each(|new| new.seen = true);
        }
        let time = |one: &Snap| DateTime::parse_from_rfc3339(&one.created_at).ok();
        match last {
            Some(last) => {
                let end = time(&last);
                let old = snaps.list.take().unwrap_or_default();
                // Otherwise some between them may be missing.
                let joined = old.first().is_some_and(|first| found.contains(&first.id));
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
    let more = older.len() >= PAGE;
    let older = without_gone(older);
    state().update(|snaps| {
        // Not after another load, or signing out.
        if let Some(list) = snaps.list.as_mut().filter(|list| list.last().is_some_and(|one| one.id == last.id)) {
            snaps.more = more;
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

/// The user looks at one: its author is told once. What a notification said of it,
/// or of a reaction to it, is known then.
pub(crate) fn see(id: &str) {
    push::dismiss(id);
    if untracked(|| one(id)).is_none_or(|one| one.seen) {
        return;
    }
    change(id, |one| one.seen = true);
    tell_seen(id.to_owned());
}

fn tell_seen(id: String) {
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

/// So long one waits for who got it, as the server has it.
const WAITS: TimeDelta = TimeDelta::hours(24);
/// Asked only so long after that, as the clocks differ.
const LATER: Duration = Duration::from_secs(if cfg!(test) { 0 } else { 5 });

/// Asks the server again when the next of those that wait is over. Which are, only
/// it says: the clock of the device may be wrong.
fn forget_in_time() {
    let next = computed(|| {
        let times = from_friends(usize::MAX).into_iter().filter_map(|one| DateTime::parse_from_rfc3339(&one.created_at).ok());
        times.map(|at| at.to_utc() + WAITS).filter(|end| *end > Utc::now()).min()
    });
    effect(move || {
        let Some(end) = next.get() else {
            return;
        };
        spawn(async move {
            timer((end - Utc::now()).to_std().unwrap_or_default() + LATER).await;
            if next.get_untracked() != Some(end) {
                return;
            }
            if let Err(error) = refresh().await {
                log::warn!("the snaps are not known: {error:?}");
            }
        });
    });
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

/// Sends what is left from before, and keeps the widget at the latest from a friend
/// that the user has not seen, while its owner lives: what a push brought may be
/// deleted meanwhile, or never have come.
pub(crate) fn run() {
    leaving::resume();
    forget_in_time();
    let latest = computed(|| loaded().then(|| from_friends(1).pop()));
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
