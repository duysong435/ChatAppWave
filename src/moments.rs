//! Moments: what the user and their friends show each other for 24 hours. They
//! are not kept on the device, but for their pictures.

use nsh_core::prelude::*;

use crate::{
    media, session,
    supabase::{
        ApiError,
        moments::{self as server, Moment, Viewer},
        posts::Picture,
        storage::{self, Bucket},
    },
};

/// The first of them first.
#[derive(Clone, Default)]
struct Moments(Vec<Moment>);

fn state() -> Signal<Moments> {
    global::<Moments>()
}

pub(crate) fn reset() {
    state().set(Moments::default());
}

pub(crate) async fn refresh() -> Result<(), ApiError> {
    let list = server::list(&session::token().await?).await?;
    if session::signed_in() {
        state().set(Moments(list));
    }
    Ok(())
}

/// Of one person, the first of them first (tracked).
pub(crate) fn of(user: &str) -> Vec<Moment> {
    state().with(|moments| moments.0.iter().filter(|one| one.author_id == user).cloned().collect())
}

pub(crate) fn one(id: &str) -> Option<Moment> {
    state().with(|moments| moments.0.iter().find(|one| one.id == id).cloned())
}

/// The friends who have some, and whether one is not seen yet: those first,
/// and who added one last before the others (tracked).
pub(crate) fn friends() -> Vec<(String, bool)> {
    let me = session::user_id();
    let mut friends: Vec<(String, bool)> = Vec::new();
    state().with(|moments| {
        for one in moments.0.iter().rev().filter(|one| one.author_id != me) {
            match friends.iter_mut().find(|(user, _)| *user == one.author_id) {
                Some((_, new)) => *new |= !one.seen,
                None => friends.push((one.author_id.clone(), !one.seen)),
            }
        }
    });
    friends.sort_by_key(|(_, new)| !new);
    friends
}

/// The user looks at a moment: its author is told once.
pub(crate) fn see(id: &str) {
    if untracked(|| one(id)).is_none_or(|one| one.seen) {
        return;
    }
    state().update(|moments| moments.0.iter_mut().filter(|one| one.id == id).for_each(|one| one.seen = true));
    let id = id.to_owned();
    // The page may show the next one, or close, before the answer is here.
    Owner::detached().run(|| {
        spawn(async move {
            let told = async { server::see(&session::token().await?, &id).await }.await;
            if let Err(error) = told {
                log::warn!("that a moment was seen is not known: {error:?}");
            }
        });
    });
}

/// After a failure the same call goes on: what the server has already stays.
pub(crate) async fn publish(id: &str, body: &str, picture: Option<&Picture>, color: usize) -> Result<(), ApiError> {
    if let Some(picture) = picture {
        media::upload(&session::token().await?, &picture.file(&session::user_id())).await?;
    }
    server::create(&session::token().await?, id, body, picture, color).await?;
    // It is there: that the list could not be loaded is no reason to try again.
    if let Err(error) = refresh().await {
        log::warn!("the moments are not up to date: {error:?}");
    }
    Ok(())
}

pub(crate) async fn viewers(id: &str) -> Result<Vec<Viewer>, ApiError> {
    server::viewers(&session::token().await?, id).await
}

/// Deletes the user's moment, and its picture.
pub(crate) async fn delete(moment: &Moment) -> Result<(), ApiError> {
    let token = session::token().await?;
    match server::delete(&token, &moment.id).await {
        // Another device did it, or its time is over.
        Err(error) if error.is("CW005") => {}
        other => other?,
    }
    if let Some(file) = moment.file() {
        // The server names one that stays as lost, a day later.
        if let Err(error) = storage::delete(&token, Bucket::Media, &[file.path]).await {
            log::warn!("the picture of a moment stays for now: {error:?}");
        }
        media::forget(&moment.id);
    }
    state().update(|moments| moments.0.retain(|one| one.id != moment.id));
    Ok(())
}
