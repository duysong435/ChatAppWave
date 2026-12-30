//! The messages the user marked with a star, and fetching all that they alone
//! see of their chats.

use std::collections::HashSet;

use nsh_core::prelude::*;

use crate::{
    hidden, labels, session,
    supabase::{ApiError, marks},
};

#[derive(Clone, Default, PartialEq)]
struct Stars(HashSet<String>);

fn state() -> Signal<Stars> {
    global::<Stars>()
}

pub(crate) fn reset() {
    state().set(Stars::default());
}

/// Whether this message has one (tracked).
pub(crate) fn on(message: &str) -> bool {
    state().with(|stars| stars.0.contains(message))
}

/// The stars, the labels and the hidden chats, as the server has them.
pub(crate) async fn refresh() -> Result<(), ApiError> {
    let own = marks::mine(&session::token().await?).await?;
    if session::signed_in() {
        batch(|| {
            hidden::learn(own.hidden);
            labels::learn(own.labels);
            let stars = Stars(own.stars.into_iter().collect());
            if state().with_untracked(|known| *known != stars) {
                state().set(stars);
            }
        });
    }
    Ok(())
}

pub(crate) async fn set(message: &str, on: bool) -> Result<(), ApiError> {
    marks::star(&session::token().await?, message, on).await?;
    state().update(|stars| {
        if on {
            stars.0.insert(message.to_owned());
        } else {
            stars.0.remove(message);
        }
    });
    Ok(())
}
