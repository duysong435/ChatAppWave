//! Where the app makes no sounds of its own for messages and calls.

use std::path::Path;

use super::Choice;

pub(super) const AVAILABLE: bool = false;

pub(super) fn choose(_kind: &str, _conversation: Option<&str>, _choice: Option<&Choice>) -> bool {
    true
}

pub(super) fn forget(_conversations: Option<&[String]>) {}

pub(super) fn length(_path: &Path) -> u64 {
    0
}

pub(super) fn address(_path: &Path) -> Option<String> {
    None
}

pub(super) async fn pick(_kind: &str, _now: Option<String>) -> Result<Option<(String, String)>, ()> {
    Err(())
}

pub(super) fn play(_kind: &str, _name: &str, _rings: bool) -> bool {
    false
}

pub(super) fn stop() {}
