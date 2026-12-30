//! The packs the user keeps at hand, and the stickers they sent last. Kept on
//! this device, until they sign out.

use nsh_core::{prelude::*, storage::Storage};
use serde::{Deserialize, Serialize};

use super::{PACKS, Pack, Sticker, named, pack};

const KEY: &str = "stickers";
/// As many as the panel shows without scrolling far.
const RECENT: usize = 20;

/// By id and name: a later version may know others.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
struct Kept {
    packs: Vec<String>,
    recent: Vec<String>,
}

/// `None` until read from the device.
#[derive(Clone, Default)]
struct Shelf(Option<Kept>);

fn read<T>(work: impl FnOnce(&Kept) -> T) -> T {
    global::<Shelf>().with(|shelf| match &shelf.0 {
        Some(kept) => work(kept),
        None => work(&saved()),
    })
}

fn saved() -> Kept {
    Storage::get_item(KEY).and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

fn change(work: impl FnOnce(&mut Kept)) {
    let mut kept = untracked(|| read(Kept::clone));
    work(&mut kept);
    let text = serde_json::to_string(&kept).unwrap_or_default();
    if Storage::set_item(KEY, &text).is_err() {
        log::error!("stickers: the packs could not be kept");
    }
    global::<Shelf>().set(Shelf(Some(kept)));
}

/// The first pack of the app, which stays, and those the user added (tracked).
pub(crate) fn packs() -> Vec<&'static Pack> {
    read(|kept| PACKS.iter().take(1).chain(kept.packs.iter().filter_map(|id| pack(id))).collect())
}

/// Whether the user has the pack at hand (tracked).
pub(crate) fn has(id: &str) -> bool {
    packs().iter().any(|pack| pack.id == id)
}

/// Adds the pack, or takes it away.
pub(crate) fn toggle(id: &str) {
    let had = untracked(|| has(id));
    change(|kept| {
        kept.packs.retain(|kept| kept != id);
        if !had {
            kept.packs.push(id.to_owned());
        }
    });
}

/// The stickers sent last, the newest first (tracked).
pub(crate) fn recent() -> Vec<&'static Sticker> {
    read(|kept| kept.recent.iter().filter_map(|name| named(name)).collect())
}

pub(crate) fn sent(sticker: &Sticker) {
    change(|kept| {
        kept.recent.retain(|name| name != sticker.name);
        kept.recent.insert(0, sticker.name.to_owned());
        kept.recent.truncate(RECENT);
    });
}

/// The user signed out.
pub(crate) fn reset() {
    Storage::remove_item(KEY);
    global::<Shelf>().set(Shelf::default());
}
