//! Where the app cannot read an address book.

use super::{Contact, Refused};

pub(super) const AVAILABLE: bool = false;

pub(super) fn allowed() -> bool {
    false
}

pub(super) async fn read() -> Result<Vec<Contact>, Refused> {
    Err(Refused::Failed)
}
