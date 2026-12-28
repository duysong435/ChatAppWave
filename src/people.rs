//! Friends, requests and blocked people.

use nsh_core::prelude::*;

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

fn state() -> Signal<People> {
    global::<People>()
}

pub(crate) fn reset() {
    state().set(People::default());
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
    let list = db::people(&session::token().await?).await?;
    if session::signed_in() {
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
