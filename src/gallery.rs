//! The pictures and videos on the device, as a chat shows them to be sent: the
//! list, and a small picture of each, made when it is first seen.

#[cfg(all(target_os = "android", not(test)))]
#[path = "gallery/android.rs"]
mod platform;
#[cfg(test)]
#[path = "gallery/fake.rs"]
mod platform;
#[cfg(not(any(target_os = "android", test)))]
#[path = "gallery/none.rs"]
mod platform;

#[cfg(all(target_os = "android", not(test)))]
pub(crate) use platform::needed;

use std::{collections::HashMap, fs, path::PathBuf, rc::Rc};

use async_channel::Sender;
use nsh_core::{platform::Lifecycle, prelude::*};

use crate::{
    chat_head,
    media::{self, on_thread},
    permit::{self, Need},
};

/// Small pictures made at the same time.
const MAKERS: usize = 3;
/// How many are listed, the newest.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
const MOST: i32 = 10_000;

/// Whether the app can read them on this device at all.
pub(crate) const AVAILABLE: bool = platform::AVAILABLE;

/// A picture or a video.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Item {
    pub(crate) id: i64,
    /// How long it is, for a video.
    pub(crate) seconds: Option<f64>,
    pub(crate) size: u64,
    pub(crate) mime: String,
    pub(crate) name: String,
}

impl Item {
    pub(crate) fn is_video(&self) -> bool {
        self.seconds.is_some()
    }
}

/// What the user lets the app see.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) enum Access {
    #[default]
    Unasked,
    All,
    /// Those the user picked, of which they can pick others.
    Picked,
    /// Asking again shows the system's question.
    Refused,
    /// Only the system's settings allow it now.
    ForGood,
}

impl Access {
    pub(crate) fn sees(self) -> bool {
        matches!(self, Self::All | Self::Picked)
    }
}

/// A copy of a picture or video, to send.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
pub(crate) struct Copied {
    pub(crate) mime: String,
    /// In pixels; none for a video.
    pub(crate) sides: Option<(f64, f64)>,
}

#[derive(Clone, Default)]
struct Gallery {
    access: Access,
    items: Option<Rc<Vec<Item>>>,
    /// By id; `None`: being made, or none can be.
    small: HashMap<i64, Option<String>>,
    /// Those seen last are made first.
    waiting: Vec<Item>,
    /// No small picture could be made; it is tried again with the next list.
    failed: Vec<Item>,
    wanted: Option<Sender<()>>,
}

fn gallery() -> Signal<Gallery> {
    global::<Gallery>()
}

fn folder() -> Option<PathBuf> {
    data_dir().map(|dir| dir.join("gallery"))
}

pub(crate) fn access() -> Access {
    gallery().with(|gallery| gallery.access)
}

/// The newest first (tracked); `None` until they are read.
pub(crate) fn items() -> Option<Rc<Vec<Item>>> {
    gallery().with(|gallery| gallery.items.clone())
}

/// The small picture of an item, once it is made (tracked).
pub(crate) fn small(id: i64) -> Option<String> {
    gallery().with(|gallery| gallery.small.get(&id).cloned()).flatten()
}

/// Has the small picture of an item that is seen made.
pub(crate) fn want(item: &Item) {
    if gallery().with_untracked(|gallery| gallery.small.contains_key(&item.id)) {
        return;
    }
    make_soon(item.clone());
}

fn make_soon(item: Item) {
    gallery().update(|gallery| {
        gallery.small.insert(item.id, None);
        gallery.waiting.push(item);
    });
    if let Some(wanted) = gallery().with_untracked(|gallery| gallery.wanted.clone()) {
        let _ = wanted.try_send(());
    }
}

fn allowed() -> Access {
    platform::allowed(gallery().with_untracked(|gallery| gallery.access))
}

/// Reads the list where it is to be shown. The system asks the user first, each time
/// until they let the app see something: once they did, only when they want to pick
/// others. It decides itself when it asks no more.
pub(crate) async fn open() {
    read(!allowed().sees()).await;
}

/// Reads the list. `ask`: the system asks the user first.
pub(crate) async fn read(ask: bool) {
    let access = if ask {
        permit::asking(Need::Pictures);
        platform::ask().await
    } else {
        allowed()
    };
    if ask && !access.sees() {
        permit::refused(Need::Pictures);
    }
    let items = if access.sees() { on_thread(platform::list).await.flatten() } else { None };
    gallery().update(|gallery| {
        gallery.access = access;
        gallery.items = access.sees().then(|| Rc::new(items.unwrap_or_default()));
    });
    // One was being written then, perhaps.
    let mut failed = Vec::new();
    gallery().update(|gallery| failed = std::mem::take(&mut gallery.failed));
    for item in failed {
        make_soon(item);
    }
}

/// Copies an item to `to`, as it is to be sent. Takes a while.
pub(crate) async fn copy(item: Item, to: PathBuf) -> Option<Copied> {
    on_thread(move || platform::copy(&item, &to)).await.flatten()
}

/// Makes the small pictures while its owner lives, and follows what the user
/// does in other apps.
pub(crate) fn run() {
    // What an earlier run left may be of pictures that are gone. Another copy of
    // the app may show them now.
    if chat_head::is_alone() {
        remove_files();
    }
    let (sender, wanted) = async_channel::unbounded();
    gallery().set(Gallery { wanted: Some(sender), ..Gallery::default() });
    for _ in 0..MAKERS {
        let wanted = wanted.clone();
        spawn(async move {
            while let Ok(()) = wanted.recv().await {
                let mut next = None;
                gallery().update(|gallery| next = gallery.waiting.pop());
                if let Some(item) = next {
                    make(item).await;
                }
            }
        });
    }
    let away = stored(false);
    effect(move || {
        let active = lifecycle() == Lifecycle::Active;
        // Without a question: the system's own takes the user away and back too.
        if active && away.get() && gallery().with_untracked(|gallery| gallery.access != Access::Unasked) {
            spawn(read(false));
        }
        away.replace(!active);
    });
}

async fn make(item: Item) {
    let Some(folder) = folder() else {
        return;
    };
    let (id, again) = (item.id, item.clone());
    let to = folder.join(format!("{id}.jpg"));
    let path = to.to_string_lossy().into_owned();
    let made = on_thread(move || fs::create_dir_all(&folder).is_ok() && platform::small(&item, &to)).await;
    gallery().update(|gallery| {
        if made == Some(true) {
            gallery.small.insert(id, Some(path));
        } else {
            gallery.failed.push(again);
        }
    });
}

fn remove_files() {
    if let Some(folder) = folder().filter(|folder| folder.exists())
        && let Err(error) = fs::remove_dir_all(folder)
    {
        log::warn!("small pictures were left on the device: {error}");
    }
}

/// The user signed out.
pub(crate) fn reset() {
    gallery().set(Gallery::default());
    remove_files();
}

/// How large an item may be to be sent.
pub(crate) fn most_bytes(item: &Item) -> u64 {
    // A picture is made smaller.
    if item.is_video() { media::MAX_VIDEO_BYTES } else { u64::MAX }
}
