//! What messages and calls sound like, as the user chose on this device: for
//! all conversations, and for some of them apart. The first outlasts signing
//! out: it says nothing about the account.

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
pub(crate) use platform::{LENGTH, KEY as SILENCED};

use std::{collections::HashMap, fs, path::PathBuf};

use nsh_core::{
    file_dialog::FileFilter,
    picker::{FilePickRequest, PickedStatus},
    prelude::*,
    storage::Storage,
};
use serde::{Deserialize, Serialize};

/// Sounds that are not Wave's, while something has them.
const OTHERS: &str = "sound:others";
/// The choices of single conversations, which go when the user signs out.
const APART: &str = "chat:sounds";
const MAX_BYTES: u64 = 20 * 1024 * 1024;
/// A message plays its sound to the end.
const LONGEST_FOR_MESSAGES_MS: u64 = 30_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Kind {
    Messages,
    Calls,
}

const KINDS: [Kind; 2] = [Kind::Messages, Kind::Calls];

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
    /// Each choice everybody has: how it is saved, and what the user reads.
    fn known(self) -> [(&'static str, &'static str); 6] {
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

/// A sound there is to choose.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Choice {
    /// How it is saved.
    pub(crate) name: String,
    /// What the user reads.
    pub(crate) label: String,
    /// Where the system finds it, if it is not Wave's.
    #[serde(default)]
    address: Option<String>,
}

/// Whether the app makes sounds the user can choose.
pub(crate) const AVAILABLE: bool = platform::AVAILABLE;

/// The names of the choices; what is not there was never chosen.
#[derive(Clone)]
struct Chosen {
    all: [Option<String>; 2],
    /// By conversation.
    apart: HashMap<String, [Option<String>; 2]>,
    others: Vec<Choice>,
}

/// Read from the device when it is first asked for.
impl Default for Chosen {
    fn default() -> Self {
        fn read<T: Default + for<'a> Deserialize<'a>>(key: &str) -> T {
            Storage::get_item(key).and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
        }
        Self { all: KINDS.map(|kind| Storage::get_item(&kind.key())), apart: read(APART), others: read(OTHERS) }
    }
}

impl Chosen {
    fn find(&self, kind: Kind, name: &str) -> Option<Choice> {
        let known = kind.known().into_iter().find(|(known, _)| *known == name);
        known
            .map(|(name, label)| Choice { name: name.to_owned(), label: tr!(label).to_owned(), address: None })
            .or_else(|| self.others.iter().find(|other| other.name == name).cloned())
    }

    fn of_all(&self, kind: Kind) -> Choice {
        let first = kind.known()[0].0;
        let chosen = self.all[kind as usize].as_deref().and_then(|name| self.find(kind, name));
        chosen.or_else(|| self.find(kind, first)).expect("Wave's first sound is known")
    }

    fn of(&self, kind: Kind, conversation: &str) -> Option<Choice> {
        self.apart.get(conversation)?[kind as usize].as_deref().and_then(|name| self.find(kind, name))
    }

    fn uses(&self, name: &str) -> bool {
        self.all.iter().chain(self.apart.values().flatten()).any(|used| used.as_deref() == Some(name))
    }
}

fn state() -> Signal<Chosen> {
    global::<Chosen>()
}

/// The choice for all conversations, or the one this conversation has apart
/// (tracked where it is read).
pub(crate) fn chosen(kind: Kind, conversation: Option<&str>) -> Option<Choice> {
    state().with(|chosen| match conversation {
        Some(conversation) => chosen.of(kind, conversation),
        None => Some(chosen.of_all(kind)),
    })
}

/// What this conversation sounds like (tracked where it is read).
pub(crate) fn heard(kind: Kind, conversation: Option<&str>) -> Choice {
    chosen(kind, conversation).unwrap_or_else(|| state().with(|chosen| chosen.of_all(kind)))
}

/// Those there are to choose from: the last is the one that is not Wave's, if
/// the user has one now.
pub(crate) fn choices(kind: Kind, conversation: Option<&str>) -> Vec<Choice> {
    let known = kind.known().map(|(name, label)| Choice { name: name.to_owned(), label: tr!(label).to_owned(), address: None });
    let other = chosen(kind, conversation).filter(|choice| choice.address.is_some());
    known.into_iter().chain(other).collect()
}

/// `None`: the conversation sounds like all others again.
pub(crate) fn choose(kind: Kind, conversation: Option<&str>, choice: Option<Choice>) -> Result<(), &'static str> {
    if !platform::choose(kind.name(), conversation, choice.as_ref()) {
        trim();
        return Err(tr!("Máy không cho dùng âm này. Hãy chọn âm khác."));
    }
    let name = choice.as_ref().map(|choice| choice.name.clone());
    state().update(|chosen| {
        if let Some(choice) = choice.filter(|choice| choice.address.is_some())
            && !chosen.others.contains(&choice)
        {
            chosen.others.push(choice);
        }
        match conversation {
            Some(conversation) => {
                chosen.apart.entry(conversation.to_owned()).or_default()[kind as usize] = name;
                chosen.apart.retain(|_, names| names.iter().any(Option::is_some));
            }
            None => chosen.all[kind as usize] = name,
        }
    });
    trim();
    Ok(())
}

/// Forgets the sounds nothing has any more, removes their files, and saves the
/// rest.
fn trim() {
    let mut chosen = state().get_untracked();
    let before = chosen.others.len();
    let others = std::mem::take(&mut chosen.others);
    chosen.others = others.into_iter().filter(|other| chosen.uses(&other.name)).collect();
    let mut saved = true;
    for (kind, name) in KINDS.into_iter().zip(&chosen.all) {
        if let Some(name) = name {
            saved &= Storage::set_item(kind.key(), name.as_str()).is_ok();
        }
    }
    let mut keep = |key: &str, text: serde_json::Result<String>, none: bool| {
        if none {
            Storage::remove_item(key);
        } else {
            saved &= text.is_ok_and(|text| Storage::set_item(key, text).is_ok());
        }
    };
    keep(OTHERS, serde_json::to_string(&chosen.others), chosen.others.is_empty());
    keep(APART, serde_json::to_string(&chosen.apart), chosen.apart.is_empty());
    if !saved {
        log::error!("sounds: the choice could not be kept");
    }
    for entry in folder().and_then(|folder| fs::read_dir(folder).ok()).into_iter().flatten().flatten() {
        if !chosen.others.iter().any(|other| entry.file_name() == other.name.as_str())
            && let Err(error) = fs::remove_file(entry.path())
        {
            log::warn!("a sound was left on the device: {error}");
        }
    }
    if chosen.others.len() != before {
        state().set(chosen);
    }
}

/// Forgets the choices for conversations the user is no longer in.
pub(crate) fn keep_conversations(ids: &[String]) {
    let gone: Vec<String> =
        state().with_untracked(|chosen| chosen.apart.keys().filter(|id| !ids.contains(id)).cloned().collect());
    if !gone.is_empty() {
        platform::forget(Some(&gone));
        state().update(|chosen| chosen.apart.retain(|id, _| !gone.contains(id)));
        trim();
    }
}

/// The user signed out: what conversations sounded like goes.
pub(crate) fn reset() {
    if state().with_untracked(|chosen| !chosen.apart.is_empty()) {
        platform::forget(None);
        state().update(|chosen| chosen.apart.clear());
        trim();
    }
}

// --- Sounds of the user's ---------------------------------------------------

fn folder() -> Option<PathBuf> {
    data_dir().map(|dir| dir.join("sounds"))
}

/// Lets the user pick a file; `None` if they do not. The app keeps a copy: the
/// file may go, and the system may not read it.
pub(crate) async fn pick_file(kind: Kind) -> Result<Option<Choice>, &'static str> {
    let music = FileFilter::new(tr!("Âm thanh"), ["mp3", "m4a", "aac", "ogg", "opus", "wav", "flac"]);
    let request = FilePickRequest::new(false, 1).max_size(MAX_BYTES).filter(music);
    let Some(file) = pick_files(request).await.into_iter().next() else {
        return Ok(None);
    };
    if file.status == PickedStatus::TooLarge {
        return Err(tr!("File lớn hơn 20 MB. Hãy chọn file nhỏ hơn."));
    }
    const UNKEPT: &str = "Không lưu được file này. Máy còn chỗ trống không?";
    let name = format!("own-{}", uuid::Uuid::new_v4().simple());
    let path = folder().ok_or(tr!(UNKEPT))?.join(&name);
    let written = path.parent().is_some_and(|folder| fs::create_dir_all(folder).is_ok())
        && fs::write(&path, file.data.bytes()).is_ok();
    let address = if !written {
        Err(tr!(UNKEPT))
    } else {
        match platform::length(&path) {
            0 => Err(tr!("Máy không phát được file này. Hãy chọn file nhạc khác.")),
            length if kind == Kind::Messages && length > LONGEST_FOR_MESSAGES_MS => {
                Err(tr!("Âm báo tin nhắn dài tối đa 30 giây. Hãy chọn file ngắn hơn."))
            }
            _ => platform::address(&path).ok_or(tr!(UNKEPT)),
        }
    };
    if address.is_err() {
        let _ = fs::remove_file(&path);
    }
    let label = file.name.rsplit_once('.').map_or(file.name.as_str(), |(label, _)| label);
    address.map(|address| Some(Choice { name, label: label.to_owned(), address: Some(address) }))
}

/// Lets the user pick among the phone's ringtones; `None` if they do not.
pub(crate) async fn pick_ringtone(kind: Kind, now: Option<Choice>) -> Result<Option<Choice>, &'static str> {
    let now = now.and_then(|now| now.address).filter(|address| address.starts_with("content://media/"));
    let picked = platform::pick(kind.name(), now).await;
    let picked = picked.map_err(|()| tr!("Máy này không có trang chọn nhạc chuông."))?;
    Ok(picked.map(|(address, label)| {
        let name = format!("phone-{}", uuid::Uuid::new_v4().simple());
        Choice { name, label, address: Some(address) }
    }))
}

// --- Playing ----------------------------------------------------------------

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
    pub(crate) fn ring(conversation: Option<&str>) -> Self {
        let choice = untracked(|| heard(Kind::Calls, conversation));
        Self { heard: platform::play(Kind::Calls.name(), &choice.name, true) }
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
        for kind in KINDS {
            for (name, _) in kind.known().into_iter().filter(|(name, _)| !["system", "silent"].contains(name)) {
                let file = folder.join(format!("{}_{name}.wav", kind.name()));
                assert!(file.exists(), "{}: run `node android/make-sounds.mjs`", file.display());
                files += 1;
            }
        }
        assert_eq!(std::fs::read_dir(folder).unwrap().count(), files, "a sound nobody can choose");
    }
}
