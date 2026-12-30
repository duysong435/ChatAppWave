//! A phone for the tests.

use nsh_core::storage::Storage;

pub(super) const AVAILABLE: bool = true;

/// Set on a phone that is silenced.
pub(crate) const KEY: &str = "fake:silenced";

pub(super) fn choose(_kind: &str, _name: &str) {}

pub(super) fn play(_kind: &str, name: &str, _rings: bool) -> bool {
    name == "silent" || Storage::get_item(KEY).is_none()
}

pub(super) fn stop() {}
