//! What messages and calls sound like, as the user chose on this device. It
//! outlasts signing out: it says nothing about the account.

#[cfg(all(target_os = "android", not(test)))]
#[path = "sounds/android.rs"]
mod platform;
#[cfg(test)]
#[path = "sounds/fake.rs"]
mod platform;
#[cfg(not(any(target_os = "android", test)))]
#[path = "sounds/none.rs"]
mod platform;

#[cfg(test)]
pub(crate) use platform::KEY as SILENCED;

use nsh_core::{prelude::*, storage::Storage};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Kind {
    Messages,
    Calls,
}

/// Wave's own come first, and of them the one an app has that was never set.
/// The names are those of `Sounds.java` and of the files in `android/res/raw`.
const MESSAGES: [(&str, &str); 6] = [
    ("wave", "Sóng"),
    ("drop", "Giọt nước"),
    ("chime", "Chuông gió"),
    ("tap", "Gõ nhẹ"),
    ("system", "Âm thanh của máy"),
    ("silent", "Im lặng"),
];
const CALLS: [(&str, &str); 6] = [
    ("wave", "Sóng"),
    ("dawn", "Bình minh"),
    ("pulse", "Nhịp nhàng"),
    ("classic", "Chuông cổ điển"),
    ("system", "Nhạc chuông của máy"),
    ("silent", "Im lặng"),
];

impl Kind {
    /// Each choice: how it is saved, and what the user reads.
    pub(crate) fn choices(self) -> [(&'static str, &'static str); 6] {
        match self {
            Self::Messages => MESSAGES,
            Self::Calls => CALLS,
        }
    }

    /// As `Sounds.java` calls it.
    fn name(self) -> &'static str {
        match self {
            Self::Messages => "messages",
            Self::Calls => "ringing",
        }
    }

    fn key(self) -> String {
        format!("sound:{}", self.name())
    }
}

/// Whether the app makes sounds the user can choose.
pub(crate) const AVAILABLE: bool = platform::AVAILABLE;

/// For messages and calls; `None` until read from the device.
#[derive(Clone, Copy, Default)]
struct Chosen([Option<&'static str>; 2]);

/// The choice (tracked where it is read).
pub(crate) fn chosen(kind: Kind) -> &'static str {
    global::<Chosen>().with(|chosen| chosen.0[kind as usize]).unwrap_or_else(|| {
        let saved = Storage::get_item(&kind.key());
        let known = kind.choices().into_iter().find(|(name, _)| saved.as_deref() == Some(*name));
        known.unwrap_or(kind.choices()[0]).0
    })
}

/// What the user reads of the choice.
pub(crate) fn label(kind: Kind) -> &'static str {
    let chosen = chosen(kind);
    kind.choices().iter().find(|(name, _)| *name == chosen).map_or("", |(_, label)| *label)
}

pub(crate) fn choose(kind: Kind, name: &'static str) {
    if Storage::set_item(&kind.key(), name).is_err() {
        log::error!("sounds: the choice could not be kept");
    }
    global::<Chosen>().update(|chosen| chosen.0[kind as usize] = Some(name));
    platform::choose(kind.name(), name);
}

/// A sound that plays until dropped.
pub(crate) struct Playing {
    /// Whether the user can hear it: not on a phone that is silenced.
    pub(crate) heard: bool,
}

impl Playing {
    /// Plays a choice once.
    pub(crate) fn try_out(kind: Kind, name: &str) -> Self {
        Self { heard: platform::play(kind.name(), name, false) }
    }

    /// Rings for a call that comes while the app is in front, as it does by
    /// itself otherwise.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub(crate) fn ring() -> Self {
        Self { heard: platform::play(Kind::Calls.name(), untracked(|| chosen(Kind::Calls)), true) }
    }
}

impl Drop for Playing {
    fn drop(&mut self) {
        platform::stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sound_of_the_app_has_its_file() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("android/res/raw");
        let mut files = 0;
        for kind in [Kind::Messages, Kind::Calls] {
            for (name, _) in kind.choices().into_iter().filter(|(name, _)| !["system", "silent"].contains(name)) {
                let file = folder.join(format!("{}_{name}.wav", kind.name()));
                assert!(file.exists(), "{}: run `node android/make-sounds.mjs`", file.display());
                files += 1;
            }
        }
        assert_eq!(std::fs::read_dir(folder).unwrap().count(), files, "a sound nobody can choose");
    }
}
