//! What a link leads to, in a few words. The server asks the site, so that the
//! site learns nothing about who reads the message.

use std::collections::HashMap;

use async_channel::Sender;
use nsh_core::prelude::*;

pub(crate) use crate::supabase::db::Preview;
use crate::{
    session,
    supabase::{
        ApiError,
        db,
    },
};

/// By address; `None`: asked for, or there is nothing to show.
#[derive(Clone, Default)]
struct Previews {
    known: HashMap<String, Option<Preview>>,
    /// Links to ask about. One worker takes them: the bubble that shows a link
    /// may go before the answer comes.
    wanted: Option<Sender<String>>,
}

fn state() -> Signal<Previews> {
    global::<Previews>()
}

pub(crate) fn reset() {
    state().set(Previews::default());
}

/// Tracked where it is read.
pub(crate) fn of(link: &str) -> Option<Preview> {
    state().with(|previews| previews.known.get(link).cloned().flatten())
}

/// Asks for a preview, once.
pub(crate) fn want(link: String) {
    let wanted = state().with_untracked(|previews| {
        previews.wanted.clone().filter(|_| !previews.known.contains_key(&link))
    });
    if let Some(wanted) = wanted {
        state().update(|previews| {
            previews.known.insert(link.clone(), None);
        });
        let _ = wanted.try_send(link);
    }
}

/// Answers what is wanted while its owner lives.
pub(crate) fn run() {
    let (sender, wanted) = async_channel::unbounded::<String>();
    state().update(|previews| previews.wanted = Some(sender));
    spawn(async move {
        while let Ok(link) = wanted.recv().await {
            let found = async { db::link_preview(&session::token().await?, &link).await }.await;
            state().update(|previews| match found {
                Ok(preview) if !preview.title.is_empty() => {
                    previews.known.insert(link, Some(preview));
                }
                Ok(_) => {}
                // Asked again the next time it shows.
                Err(ApiError::Network) => {
                    previews.known.remove(&link);
                }
                Err(error) => log::warn!("a link has no preview: {error:?}"),
            });
        }
    });
}
