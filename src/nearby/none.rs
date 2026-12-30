//! Where the app cannot tell where the device is.

use super::{Place, Refused};

pub(super) const AVAILABLE: bool = false;

pub(super) async fn find(_exact: bool) -> Result<Place, Refused> {
    Err(Refused::Failed)
}
