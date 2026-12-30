//! Where a call needs nothing of the system besides the web view.

pub(super) async fn keep_awake(_on: bool) {}

pub(super) async fn allow_media() {}

/// Whether the user can choose where a call is heard.
pub(super) const HAS_SPEAKER: bool = cfg!(test);

pub(super) async fn route(speaker: bool, _start: bool) -> bool {
    speaker
}

pub(super) async fn end_audio() {}
