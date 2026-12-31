//! Round videos play where they are in the chat, one at a time.

use nsh_core::prelude::*;

use super::player;

#[derive(Clone, PartialEq)]
struct Playing {
    id: String,
    paused: bool,
}

fn state() -> Signal<Option<Playing>> {
    global::<Option<Playing>>()
}

/// Whether the round video of message `id` is on, and then whether it is paused
/// (tracked).
pub(crate) fn playing(id: &str) -> Option<bool> {
    state().with(|now| now.as_ref().filter(|now| now.id == id).map(|now| now.paused))
}

/// Plays the round video of message `id`, or pauses it, or has it go on.
pub(crate) fn toggle(id: &str) {
    let paused = state().with_untracked(|now| now.as_ref().is_some_and(|now| now.id == id && !now.paused));
    if !paused {
        player::pause();
    }
    state().set(Some(Playing { id: id.to_owned(), paused }));
}

/// Pauses whichever is on.
pub(crate) fn pause() {
    if state().with_untracked(|now| now.as_ref().is_some_and(|now| !now.paused)) {
        state().update(|now| {
            if let Some(now) = now {
                now.paused = true;
            }
        });
    }
}

/// The round video of message `id` ended, or is out of sight.
pub(crate) fn stop(id: &str) {
    if state().with_untracked(|now| now.as_ref().is_some_and(|now| now.id == id)) {
        state().set(None);
    }
}

pub(super) fn reset() {
    state().set(None);
}
