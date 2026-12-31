//! Where the app cannot read the pictures on the device: the system's own
//! chooser is there instead.

use std::path::Path;

use super::{Access, Copied, Item};

pub(super) const AVAILABLE: bool = false;

pub(super) async fn ask() -> Access {
    Access::ForGood
}

pub(super) fn allowed(before: Access) -> Access {
    before
}

pub(super) fn list() -> Option<Vec<Item>> {
    None
}

pub(super) fn small(_: &Item, _: &Path) -> bool {
    false
}

pub(super) fn copy(_: &Item, _: &Path) -> Option<Copied> {
    None
}
