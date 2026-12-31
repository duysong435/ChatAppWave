//! Where the system has no bubbles.

use super::Setting;

pub(super) fn any() -> bool {
    false
}

pub(super) async fn asked() -> Option<String> {
    None
}

pub(super) fn seen(_seen: bool) {}

pub(super) async fn open_app(_conversation: String) {}

pub(super) async fn open(_conversation: String, _title: String, _last: String) -> bool {
    false
}

pub(super) async fn end() {}

pub(super) fn setting() -> Option<Setting> {
    None
}

pub(super) async fn open_settings() {}

pub(super) fn faces(_faces: &[(String, String)]) {}

pub(super) fn forget() {}

pub(super) fn hide(_conversation: &str) {}
