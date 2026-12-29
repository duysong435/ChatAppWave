//! Where the app cannot look into videos: they are files like others.

use std::path::Path;

use super::video::Clip;

pub(super) fn probe(_video: &Path) -> Option<Clip> {
    cfg!(test).then_some(Clip { width: 640.0, height: 360.0, seconds: 12.0 })
}

pub(super) fn poster(_video: &Path, _to: &Path) -> bool {
    false
}

/// In a test, makes any video small but one whose first letters are `long`.
pub(super) fn shrink(from: &Path, to: &Path, _bytes: u64) -> bool {
    cfg!(test)
        && std::fs::read(from).is_ok_and(|video| !video.starts_with(b"long"))
        && std::fs::write(to, b"small").is_ok()
}
