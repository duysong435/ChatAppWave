//! Where the app has no widget.

use super::Shown;

pub(super) fn can_add() -> bool {
    false
}

pub(super) fn add() {}

pub(super) fn show(shown: &Shown) {
    let Shown { id, path, name, body, at } = shown;
    log::debug!("no widget for {id} of {name} at {at}: {path}, {body}");
}

pub(super) fn clear() {}

pub(super) fn guard(on: bool) {
    log::debug!("the screen is not guarded: {on}");
}
