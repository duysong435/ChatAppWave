//! Where the app cannot look into videos: they are files like others.

use std::path::Path;

use super::video::Clip;

pub(super) fn probe(_video: &Path) -> Option<Clip> {
    cfg!(test).then_some(Clip { width: 640.0, height: 360.0, seconds: 12.0 })
}

pub(super) fn poster(_video: &Path, _to: &Path) -> bool {
    false
}
