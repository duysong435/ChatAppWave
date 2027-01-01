//! The pack everybody has, which comes with the app: Fluent Emoji by
//! Microsoft, under the MIT license in `assets/stickers/LICENSE`. All others are
//! in the store.

use nsh_core::{element::ImageAsset, prelude::*};

use super::{Pack, Sticker};

pub(crate) const ID: &str = "basic";

struct Bundled {
    /// Kept in messages: it stays what it is.
    name: &'static str,
    emoji: &'static str,
    picture: ImageAsset,
}

const STICKERS: &[Bundled] = &[
    Bundled { name: "love", emoji: "🥰", picture: asset!("stickers/love.png") },
    Bundled { name: "kiss", emoji: "😘", picture: asset!("stickers/kiss.png") },
    Bundled { name: "laugh", emoji: "🤣", picture: asset!("stickers/laugh.png") },
    Bundled { name: "party", emoji: "🥳", picture: asset!("stickers/party.png") },
    Bundled { name: "cool", emoji: "😎", picture: asset!("stickers/cool.png") },
    Bundled { name: "star-eyes", emoji: "🤩", picture: asset!("stickers/star-eyes.png") },
    Bundled { name: "think", emoji: "🤔", picture: asset!("stickers/think.png") },
    Bundled { name: "sleep", emoji: "😴", picture: asset!("stickers/sleep.png") },
    Bundled { name: "cry", emoji: "😭", picture: asset!("stickers/cry.png") },
    Bundled { name: "shock", emoji: "😱", picture: asset!("stickers/shock.png") },
    Bundled { name: "sick", emoji: "🤒", picture: asset!("stickers/sick.png") },
    Bundled { name: "melt", emoji: "🫠", picture: asset!("stickers/melt.png") },
    Bundled { name: "salute", emoji: "🫡", picture: asset!("stickers/salute.png") },
    Bundled { name: "cat-love", emoji: "😻", picture: asset!("stickers/cat-love.png") },
    Bundled { name: "cat-cry", emoji: "😿", picture: asset!("stickers/cat-cry.png") },
    Bundled { name: "monkey", emoji: "🙈", picture: asset!("stickers/monkey.png") },
    Bundled { name: "dog", emoji: "🐶", picture: asset!("stickers/dog.png") },
    Bundled { name: "panda", emoji: "🐼", picture: asset!("stickers/panda.png") },
    Bundled { name: "unicorn", emoji: "🦄", picture: asset!("stickers/unicorn.png") },
    Bundled { name: "chick", emoji: "🐥", picture: asset!("stickers/chick.png") },
    Bundled { name: "robot", emoji: "🤖", picture: asset!("stickers/robot.png") },
    Bundled { name: "ghost", emoji: "👻", picture: asset!("stickers/ghost.png") },
    Bundled { name: "heart", emoji: "❤️", picture: asset!("stickers/heart.png") },
    Bundled { name: "broken-heart", emoji: "💔", picture: asset!("stickers/broken-heart.png") },
    Bundled { name: "fire", emoji: "🔥", picture: asset!("stickers/fire.png") },
    Bundled { name: "gift", emoji: "🎁", picture: asset!("stickers/gift.png") },
    Bundled { name: "cake", emoji: "🎂", picture: asset!("stickers/cake.png") },
    Bundled { name: "rocket", emoji: "🚀", picture: asset!("stickers/rocket.png") },
    Bundled { name: "trophy", emoji: "🏆", picture: asset!("stickers/trophy.png") },
    Bundled { name: "popper", emoji: "🎉", picture: asset!("stickers/popper.png") },
];

pub(crate) fn pack() -> Pack {
    Pack {
        id: ID.to_owned(),
        title: tr!("Cơ bản").to_owned(),
        stickers: STICKERS.iter().map(|s| Sticker { id: s.name.to_owned(), words: s.emoji.to_owned() }).collect(),
        ..Pack::default()
    }
}

pub(super) fn picture(id: &str) -> Option<ImageAsset> {
    STICKERS.iter().find(|sticker| sticker.name == id).map(|sticker| sticker.picture)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::{chat::words::only_emoji, stickers::pictures};

    #[test]
    fn a_sticker_is_known_by_its_name() {
        let mut names = HashSet::new();
        for Sticker { id, words } in pack().stickers {
            assert!(only_emoji(&words) && pictures::is_name(&id) && picture(&id).is_some(), "{id}");
            assert!(names.insert(id.clone()), "{id} twice");
        }
        assert!(picture("../a").is_none());
    }
}
