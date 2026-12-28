//! Where the app does not record.

use std::path::Path;

pub(crate) const AVAILABLE: bool = false;

pub(crate) async fn allowed() -> bool {
    false
}
pub(crate) fn start(_path: &Path) -> bool {
    false
}
pub(crate) fn stop() -> bool {
    false
}
