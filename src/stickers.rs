//! Stickers: those users make are in `own`. The app's here: Fluent Emoji by Microsoft, under the MIT license in
//! `assets/stickers/LICENSE`. A message with one carries its name; its words are
//! the emoji it is like, for lists, notifications and apps without it.

pub(crate) mod make;
pub(crate) mod own;

use nsh_core::{element::ImageAsset, prelude::*};

pub(crate) struct Sticker {
    pub(crate) name: &'static str,
    pub(crate) emoji: &'static str,
    pub(crate) picture: ImageAsset,
}

/// A name stays what it is: messages keep it.
pub(crate) const STICKERS: &[Sticker] = &[
    Sticker { name: "love", emoji: "🥰", picture: asset!("stickers/love.png") },
    Sticker { name: "kiss", emoji: "😘", picture: asset!("stickers/kiss.png") },
    Sticker { name: "laugh", emoji: "🤣", picture: asset!("stickers/laugh.png") },
    Sticker { name: "party", emoji: "🥳", picture: asset!("stickers/party.png") },
    Sticker { name: "cool", emoji: "😎", picture: asset!("stickers/cool.png") },
    Sticker { name: "star-eyes", emoji: "🤩", picture: asset!("stickers/star-eyes.png") },
    Sticker { name: "think", emoji: "🤔", picture: asset!("stickers/think.png") },
    Sticker { name: "sleep", emoji: "😴", picture: asset!("stickers/sleep.png") },
    Sticker { name: "cry", emoji: "😭", picture: asset!("stickers/cry.png") },
    Sticker { name: "shock", emoji: "😱", picture: asset!("stickers/shock.png") },
    Sticker { name: "sick", emoji: "🤒", picture: asset!("stickers/sick.png") },
    Sticker { name: "melt", emoji: "🫠", picture: asset!("stickers/melt.png") },
    Sticker { name: "salute", emoji: "🫡", picture: asset!("stickers/salute.png") },
    Sticker { name: "cat-love", emoji: "😻", picture: asset!("stickers/cat-love.png") },
    Sticker { name: "cat-cry", emoji: "😿", picture: asset!("stickers/cat-cry.png") },
    Sticker { name: "monkey", emoji: "🙈", picture: asset!("stickers/monkey.png") },
    Sticker { name: "dog", emoji: "🐶", picture: asset!("stickers/dog.png") },
    Sticker { name: "panda", emoji: "🐼", picture: asset!("stickers/panda.png") },
    Sticker { name: "unicorn", emoji: "🦄", picture: asset!("stickers/unicorn.png") },
    Sticker { name: "chick", emoji: "🐥", picture: asset!("stickers/chick.png") },
    Sticker { name: "robot", emoji: "🤖", picture: asset!("stickers/robot.png") },
    Sticker { name: "ghost", emoji: "👻", picture: asset!("stickers/ghost.png") },
    Sticker { name: "heart", emoji: "❤️", picture: asset!("stickers/heart.png") },
    Sticker { name: "broken-heart", emoji: "💔", picture: asset!("stickers/broken-heart.png") },
    Sticker { name: "fire", emoji: "🔥", picture: asset!("stickers/fire.png") },
    Sticker { name: "gift", emoji: "🎁", picture: asset!("stickers/gift.png") },
    Sticker { name: "cake", emoji: "🎂", picture: asset!("stickers/cake.png") },
    Sticker { name: "rocket", emoji: "🚀", picture: asset!("stickers/rocket.png") },
    Sticker { name: "trophy", emoji: "🏆", picture: asset!("stickers/trophy.png") },
    Sticker { name: "popper", emoji: "🎉", picture: asset!("stickers/popper.png") },
];

pub(crate) fn named(name: &str) -> Option<&'static Sticker> {
    STICKERS.iter().find(|sticker| sticker.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::words::only_emoji;

    #[test]
    fn a_sticker_is_known_by_its_name() {
        for sticker in STICKERS {
            assert!(only_emoji(sticker.emoji), "{}", sticker.name);
            assert_eq!(named(sticker.name).map(|found| found.emoji), Some(sticker.emoji));
        }
        assert!(named("../a").is_none());
    }
}
