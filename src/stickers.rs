//! Stickers: those users make are in `own`; the app's come in `packs`, of which
//! the user keeps some at hand (`shelf`). A message with one of the app's
//! carries its name; its words are the emoji it is like, for lists,
//! notifications and apps without it.

pub(crate) mod make;
pub(crate) mod own;
mod packs;
pub(crate) mod shelf;

use nsh_core::element::ImageAsset;

pub(crate) use packs::PACKS;

pub(crate) struct Sticker {
    pub(crate) name: &'static str,
    pub(crate) emoji: &'static str,
    pub(crate) picture: ImageAsset,
}

/// Stickers that are kept at hand or not together.
pub(crate) struct Pack {
    pub(crate) id: &'static str,
    pub(crate) title: &'static str,
    pub(crate) stickers: &'static [Sticker],
}

pub(crate) fn named(name: &str) -> Option<&'static Sticker> {
    PACKS.iter().flat_map(|pack| pack.stickers).find(|sticker| sticker.name == name)
}

pub(crate) fn pack(id: &str) -> Option<&'static Pack> {
    PACKS.iter().find(|pack| pack.id == id)
}

/// The pack this sticker is in.
pub(crate) fn pack_of(name: &str) -> Option<&'static Pack> {
    PACKS.iter().find(|pack| pack.stickers.iter().any(|sticker| sticker.name == name))
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::chat::words::only_emoji;

    #[test]
    fn a_sticker_is_known_by_its_name() {
        let mut names = HashSet::new();
        for pack in PACKS {
            for sticker in pack.stickers {
                let name = sticker.name;
                assert!(only_emoji(sticker.emoji), "{name}");
                assert!(names.insert(name), "{name} twice");
                // As the database checks it.
                assert!(name.len() <= 30 && name.chars().all(|c| c.is_ascii_lowercase() || c == '-'), "{name}");
                assert_eq!(named(name).map(|found| found.emoji), Some(sticker.emoji));
                assert_eq!(pack_of(name).map(|found| found.id), Some(pack.id));
            }
        }
        assert!(named("../a").is_none());
    }
}
