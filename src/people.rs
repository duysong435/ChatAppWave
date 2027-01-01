//! Friends, requests and blocked people.

use std::{collections::HashMap, time::Duration};

use nsh_core::{platform::Lifecycle, prelude::*, time::unix_ms};

use crate::{
    session,
    supabase::{
        ApiError,
        db::{self, Person, Relation},
    },
};

/// `None` until first loaded.
#[derive(Clone, Default)]
struct People(Option<Vec<Person>>);

/// How often the app says that the user is here.
const CHECK_IN: Duration = Duration::from_secs(45);
/// Somebody seen this short ago has the app open.
const ONLINE_MS: f64 = 100_000.0;

/// When each friend last had the app open, by this device's clock.
#[derive(Clone, Default)]
struct Seen(HashMap<String, f64>);

fn seen() -> Signal<Seen> {
    global::<Seen>()
}

/// The path of each known person's picture.
#[derive(Clone, Default)]
struct Pictures(HashMap<String, Option<String>>);

fn pictures() -> Signal<Pictures> {
    global::<Pictures>()
}

/// How the user calls others, by id.
#[derive(Clone, Default)]
struct Nicknames(HashMap<String, String>);

fn nicknames() -> Signal<Nicknames> {
    global::<Nicknames>()
}

/// The name the user gave to somebody, if they did.
pub(crate) fn nickname(user_id: &str) -> Option<String> {
    nicknames().with(|names| names.0.get(user_id).cloned())
}

/// Calls somebody so for the user only; empty: by their own name again.
pub(crate) async fn set_nickname(user_id: &str, name: &str) -> Result<(), ApiError> {
    let name = name.trim();
    db::set_nickname(&session::token().await?, user_id, name).await?;
    nicknames().update(|names| {
        if name.is_empty() {
            names.0.remove(user_id);
        } else {
            names.0.insert(user_id.to_owned(), name.to_owned());
        }
    });
    Ok(())
}

fn state() -> Signal<People> {
    global::<People>()
}

pub(crate) fn reset() {
    state().set(People::default());
    seen().set(Seen::default());
    pictures().set(Pictures::default());
    nicknames().set(Nicknames::default());
}

/// Takes over the pictures a list of people came with.
pub(crate) fn learn_pictures(of: impl Iterator<Item = (String, Option<String>)>) {
    let new: Vec<_> = pictures()
        .with_untracked(|known| of.filter(|(user, path)| known.0.get(user) != Some(path)).collect());
    if !new.is_empty() {
        pictures().update(|known| known.0.extend(new));
    }
}

/// The path of a person's picture, if they have one that is known.
pub(crate) fn picture(user_id: &str) -> Option<String> {
    pictures().with(|known| known.0.get(user_id).cloned().flatten())
}

/// Says that the user is here, and learns which friends are, while the app is
/// in front.
pub(crate) fn follow() {
    effect(move || {
        if lifecycle() != Lifecycle::Active {
            return;
        }
        // Leaving the app reruns the effect, which ends this.
        spawn(async move {
            loop {
                check_in().await;
                timer(CHECK_IN).await;
            }
        });
    });
}

async fn check_in() {
    let friends = async { db::check_in(&session::token().await?).await }.await;
    // Unknown is better than "online" from before the network went.
    let friends = friends.unwrap_or_default();
    let now = unix_ms();
    #[allow(clippy::cast_precision_loss)]
    let times = friends.into_iter().map(|f| (f.user_id, now - f.seconds as f64 * 1000.0));
    seen().set(Seen(times.collect()));
}

/// Whether friends see when the user is here.
pub(crate) async fn activity_shown() -> Result<bool, ApiError> {
    db::activity_shown(&session::token().await?).await
}

/// Who hides it does not see it of others either.
pub(crate) async fn show_activity(shown: bool) -> Result<(), ApiError> {
    db::set_activity_shown(&session::token().await?, shown).await?;
    check_in().await;
    Ok(())
}

pub(crate) fn is_online(user_id: &str) -> bool {
    seen().with(|seen| seen.0.get(user_id).is_some_and(|at| unix_ms() - at < ONLINE_MS))
}

/// When a friend was last here, in words; empty for others.
pub(crate) fn last_seen(user_id: &str) -> String {
    let Some(at) = seen().with(|seen| seen.0.get(user_id).copied()) else {
        return String::new();
    };
    let ago = unix_ms() - at;
    let minutes = (ago / 60_000.0).round();
    if ago < ONLINE_MS {
        tr!("Đang hoạt động").to_owned()
    } else if minutes < 60.0 {
        tr!("Hoạt động {minutes} phút trước", minutes)
    } else if minutes < 48.0 * 60.0 {
        tr!("Hoạt động {0} giờ trước", (minutes / 60.0).round())
    } else {
        tr!("Hoạt động {0} ngày trước", (minutes / 1440.0).round())
    }
}

pub(crate) fn loaded() -> bool {
    state().with(|people| people.0.is_some())
}

/// Everybody in a relation, by name (tracked where it is read).
pub(crate) fn all(relation: Relation) -> Vec<Person> {
    state().with(|people| {
        people.0.iter().flatten().filter(|person| person.state == relation).cloned().collect()
    })
}

pub(crate) fn requests() -> usize {
    state().with(|people| {
        people.0.iter().flatten().filter(|p| p.state == Relation::Incoming).count()
    })
}

pub(crate) fn relation(user_id: &str) -> Option<Relation> {
    state().with(|people| {
        people.0.iter().flatten().find(|p| p.profile.id == user_id).map(|p| p.state)
    })
}

pub(crate) async fn refresh() -> Result<(), ApiError> {
    let token = session::token().await?;
    let list = db::people(&token).await?;
    match db::nicknames(&token).await {
        Ok(names) if session::signed_in() => nicknames().set(Nicknames(names.into_iter().collect())),
        Ok(_) => {}
        Err(error) => log::warn!("the names given to others are not known: {error:?}"),
    }
    if session::signed_in() {
        learn_pictures(list.iter().map(|p| (p.profile.id.clone(), p.profile.avatar_path.clone())));
        state().set(People(Some(list)));
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Change {
    /// Asks, or accepts their request.
    Add,
    /// Ends, declines or takes back.
    Remove,
    Block,
    Unblock,
}

pub(crate) async fn change(user_id: &str, change: Change) -> Result<(), ApiError> {
    let token = session::token().await?;
    match change {
        Change::Add => db::add_friend(&token, user_id).await?,
        Change::Remove => db::remove_friend(&token, user_id).await?,
        Change::Block => db::set_blocked(&token, user_id, true).await?,
        Change::Unblock => db::set_blocked(&token, user_id, false).await?,
    }
    refresh().await
}
