//! A phone whose bubbles the tests see in the app's storage.

use nsh_core::storage::Storage;

use super::Setting;

/// Set to have bubbles in the settings.
pub(crate) const SETTING: &str = "head:setting";
pub(crate) const ENDED: &str = "head:ended";
/// Holds the conversation the app itself was opened at.
pub(crate) const OPENED_APP: &str = "head:app";

/// Holds the conversation the system forgot last.
pub(crate) const HIDDEN: &str = "head:hidden";

pub(super) fn any() -> bool {
    false
}

pub(super) async fn asked() -> Option<String> {
    None
}

pub(super) fn seen(_seen: bool) {}

pub(super) async fn open_app(conversation: String) {
    Storage::set_item(OPENED_APP, conversation).unwrap();
}

pub(super) async fn end() {
    Storage::set_item(ENDED, "1").unwrap();
}

pub(super) fn setting() -> Option<Setting> {
    Storage::get_item(SETTING).map(|_| Setting::Chosen)
}

pub(super) async fn open_settings() {}

pub(super) fn faces(_faces: &[(String, String)]) {}

pub(super) fn forget() {}

pub(super) fn hide(conversation: &str) {
    Storage::set_item(HIDDEN, conversation).unwrap();
}
