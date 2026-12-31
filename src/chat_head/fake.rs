//! A phone whose bubbles the tests see in the app's storage.

use nsh_core::storage::Storage;

use super::Setting;

/// Set to have bubbles in the settings.
pub(crate) const SETTING: &str = "head:setting";
pub(crate) const SETTINGS_OPENED: &str = "head:settings";
pub(crate) const ENDED: &str = "head:ended";
/// Holds the conversation the app itself was opened at.
pub(crate) const OPENED_APP: &str = "head:app";

/// Holds the conversation whose bubble the user asked for.
pub(crate) const OPENED: &str = "head:opened";
/// Set where the system lets no bubble open.
pub(crate) const REFUSES: &str = "head:refuses";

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

pub(super) async fn open(conversation: String, _title: String, _last: String) -> bool {
    if Storage::get_item(REFUSES).is_some() {
        return false;
    }
    Storage::set_item(OPENED, conversation).unwrap();
    true
}

pub(super) async fn end() {
    Storage::set_item(ENDED, "1").unwrap();
}

pub(super) fn setting() -> Option<Setting> {
    Storage::get_item(SETTING).map(|_| Setting::Chosen)
}

pub(super) async fn open_settings() {
    Storage::set_item(SETTINGS_OPENED, "1").unwrap();
}

pub(super) fn faces(_faces: &[(String, String)]) {}

pub(super) fn forget() {}

pub(super) fn hide(conversation: &str) {
    Storage::set_item(HIDDEN, conversation).unwrap();
}
