//! What was written in a conversation and not sent, kept until it is.

use std::{collections::HashMap, time::Duration};

use nsh_core::{prelude::*, storage::Storage};

use super::cache;

#[derive(Clone, Default)]
struct Drafts(HashMap<String, String>);

fn state() -> Signal<Drafts> {
    global::<Drafts>()
}

/// Empty when there is none (tracked where it is read).
pub(crate) fn draft(conversation: &str) -> String {
    state().with(|drafts| drafts.0.get(conversation).cloned().unwrap_or_default())
}

pub(crate) fn keep_draft(conversation: &str, text: &str) {
    let text = if text.trim().is_empty() { "" } else { text };
    if untracked(|| draft(conversation)) == text {
        return;
    }
    state().update(|drafts| {
        if text.is_empty() {
            drafts.0.remove(conversation);
        } else {
            drafts.0.insert(conversation.to_owned(), text.to_owned());
        }
    });
}

pub(super) fn reset() {
    state().set(Drafts::default());
}

/// Loads the drafts, and saves them a moment after each change.
pub(super) fn run() {
    state().set(Drafts(cache::drafts()));
    // Written in a bubble, or in the app by a bubble's side.
    Storage::on_change(|change| {
        if change.key() == Some(cache::DRAFTS) {
            state().set(Drafts(cache::drafts()));
        }
    });
    let first = signal(true);
    effect(move || {
        let drafts = state().get();
        if first.get_untracked() {
            first.set(false);
            return;
        }
        // A rerun cancels the one before it.
        spawn(async move {
            timer(Duration::from_millis(400)).await;
            cache::save_drafts(&drafts.0);
        });
    });
}
