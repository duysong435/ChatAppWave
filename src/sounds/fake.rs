//! A phone for the tests.

use std::path::Path;

use nsh_core::storage::Storage;

use super::Choice;

pub(super) const AVAILABLE: bool = true;

/// Set on a phone that is silenced.
pub(crate) const KEY: &str = "fake:silenced";
/// How long the user's files play, in milliseconds, if not ten seconds.
pub(crate) const LENGTH: &str = "fake:length";

pub(super) fn choose(_kind: &str, _conversation: Option<&str>, choice: Option<&Choice>) -> bool {
    choice.is_none_or(|choice| choice.address.as_deref() != Some("content://media/refused"))
}

pub(super) fn forget(_conversations: Option<&[String]>) {}

pub(super) fn length(_path: &Path) -> u64 {
    Storage::get_item(LENGTH).map_or(10_000, |length| length.parse().unwrap())
}

pub(super) fn address(path: &Path) -> Option<String> {
    Some(format!("content://wave.files/{}", path.file_name()?.to_str()?))
}

/// The user picks the same ringtone, which Android refuses for messages.
pub(super) async fn pick(kind: &str, _now: Option<String>) -> Result<Option<(String, String)>, ()> {
    let id = if kind == "messages" { "refused" } else { "7" };
    Ok(Some((format!("content://media/{id}"), "Argon".to_owned())))
}

pub(super) fn play(_kind: &str, name: &str, _rings: bool) -> bool {
    name == "silent" || Storage::get_item(KEY).is_none()
}

pub(super) fn stop() {}
