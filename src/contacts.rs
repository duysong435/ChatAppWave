//! The phone's address book.

#[cfg(all(target_os = "android", not(test)))]
#[path = "contacts/android.rs"]
mod platform;
#[cfg(test)]
#[path = "contacts/fake.rs"]
mod platform;
#[cfg(not(any(target_os = "android", test)))]
#[path = "contacts/none.rs"]
mod platform;

use crate::permit::{self, Need};

/// A name in the address book, and a number of it as written there.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Contact {
    pub(crate) name: String,
    pub(crate) phone: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) enum Refused {
    /// The user said no; asking again may show the system's question.
    ByUser,
    /// Only the system's settings allow it now.
    ForGood,
    /// It could not be read.
    Failed,
}

/// Whether this device has an address book the app can read.
pub(crate) const AVAILABLE: bool = platform::AVAILABLE;

/// Whether the user allowed it before.
pub(crate) fn allowed() -> bool {
    platform::allowed()
}

/// Reads the address book, after asking the user if need be.
pub(crate) async fn read() -> Result<Vec<Contact>, Refused> {
    permit::asking(Need::Contacts);
    let read = platform::read().await;
    if matches!(read, Err(Refused::ByUser | Refused::ForGood)) {
        permit::refused(Need::Contacts);
    }
    read
}
