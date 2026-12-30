//! Stickers: those users make are in `own`; packs of them come with the app
//! (`basic`) or from the store on the server, of which the user keeps some at
//! hand (`shelf`). A message with one of a pack names it; its words are for
//! lists, notifications and apps that cannot show the picture (`pictures`).

pub(crate) mod basic;
pub(crate) mod credits;
pub(crate) mod make;
pub(crate) mod own;
pub(crate) mod pictures;
pub(crate) mod shelf;

use serde::{Deserialize, Serialize};

/// The words of a sticker that is like no emoji, as the server has them.
const WORDS: &str = "Sticker";

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub(crate) struct Sticker {
    /// Kept in messages, and the name of its picture.
    pub(crate) id: String,
    /// The emoji it is like, if there is one.
    pub(crate) words: String,
}

impl Sticker {
    /// One that a user shared.
    pub(crate) fn of_a_user(id: String) -> Self {
        Self { id, words: WORDS.to_owned() }
    }

    /// For screen readers.
    pub(crate) fn label(&self) -> String {
        if self.words == WORDS { WORDS.to_owned() } else { format!("{WORDS} {}", self.words) }
    }
}

/// Stickers that are kept at hand or not together.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub(crate) struct Pack {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) stickers: Vec<Sticker>,
    /// Who shared it; Wave if nobody did.
    #[serde(default)]
    pub(crate) author_id: Option<String>,
    #[serde(default)]
    pub(crate) author: Option<String>,
    /// Out of the store until reports of it were looked at.
    #[serde(default)]
    pub(crate) hidden: bool,
}
