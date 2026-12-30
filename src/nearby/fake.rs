//! A device that is where the tests say: in Saigon, unless an app's storage
//! has why it does not know. Tests run at once, so nothing here is shared.

use nsh_core::storage::Storage;

use super::{Place, Refused};

pub(super) const AVAILABLE: bool = true;
pub(crate) const KEY: &str = "no-place";

pub(super) async fn find(_exact: bool) -> Result<Place, Refused> {
    match Storage::get_item(KEY).as_deref() {
        None => Ok(Place { lat: 10.776_912, lon: 106.700_987 }),
        Some("by user") => Err(Refused::ByUser),
        Some("for good") => Err(Refused::ForGood),
        Some("off") => Err(Refused::Off),
        Some(_) => Err(Refused::Failed),
    }
}
