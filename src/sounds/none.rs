//! Where the app makes no sounds of its own for messages and calls.

pub(super) const AVAILABLE: bool = false;

pub(super) fn choose(_kind: &str, _name: &str) {}

pub(super) fn play(_kind: &str, _name: &str, _rings: bool) -> bool {
    false
}

pub(super) fn stop() {}
