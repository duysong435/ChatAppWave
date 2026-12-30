//! The packs the user keeps at hand, and the stickers they sent last. The
//! server knows the packs, so all their devices have them; this one keeps a
//! copy of both until they sign out.

use nsh_core::{prelude::*, storage::Storage};
use serde::{Deserialize, Serialize};

use super::{Pack, Sticker, basic, pictures};
use crate::{
    session,
    supabase::{
        ApiError,
        stickers::{self, Which},
    },
};

const KEY: &str = "stickers";
/// As many as the panel shows without scrolling far.
const RECENT: usize = 20;

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
struct Kept {
    packs: Vec<Pack>,
    recent: Vec<Sticker>,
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
    // What was asked for before the user signed out is not theirs to keep.
    if !untracked(session::signed_in) {
        return;
    }
    let mut kept = untracked(|| read(Kept::clone));
    work(&mut kept);
    let text = serde_json::to_string(&kept).unwrap_or_default();
    if Storage::set_item(KEY, &text).is_err() {
        log::error!("stickers: the packs could not be kept");
    }
    global::<Shelf>().set(Shelf(Some(kept)));
}

/// The packs from the store, in the order they were added (tracked).
pub(crate) fn packs() -> Vec<Pack> {
    read(|kept| kept.packs.clone())
}

/// Whether the user has the pack at hand (tracked).
pub(crate) fn has(id: &str) -> bool {
    id == basic::ID || read(|kept| kept.packs.iter().any(|pack| pack.id == id))
}

/// Whether this sticker is in a pack at hand (tracked).
pub(crate) fn holds(sticker: &str) -> bool {
    basic::picture(sticker).is_some()
        || read(|kept| kept.packs.iter().any(|pack| pack.stickers.iter().any(|of| of.id == sticker)))
}

/// Asks the server, which another device may have told of others.
pub(crate) async fn refresh() -> Result<(), ApiError> {
    let before = untracked(packs);
    let known = stickers::packs(&session::token().await?, Which::Kept, "", 0).await?;
    // What the user did meanwhile is newer than the answer.
    if known != before && before == untracked(packs) {
        change(|kept| kept.packs = known);
    }
    Ok(())
}

/// Has the pack at hand, with all its pictures.
pub(crate) async fn add(pack: &Pack) -> Result<(), ApiError> {
    stickers::keep(&session::token().await?, &pack.id, true).await?;
    change(|kept| {
        kept.packs.retain(|kept| kept.id != pack.id);
        kept.packs.push(pack.clone());
    });
    pictures::want_all(pack);
    Ok(())
}

pub(crate) async fn take_away(pack: &str) -> Result<(), ApiError> {
    stickers::keep(&session::token().await?, pack, false).await?;
    change(|kept| kept.packs.retain(|kept| kept.id != pack));
    Ok(())
}

/// The stickers sent last, the newest first (tracked).
pub(crate) fn recent() -> Vec<Sticker> {
    read(|kept| kept.recent.clone())
}

pub(crate) fn sent(sticker: &Sticker) {
    change(|kept| {
        kept.recent.retain(|recent| recent.id != sticker.id);
        kept.recent.insert(0, sticker.clone());
        kept.recent.truncate(RECENT);
    });
}

/// The user signed out.
pub(crate) fn reset() {
    Storage::remove_item(KEY);
    global::<Shelf>().set(Shelf::default());
    pictures::clear();
}
