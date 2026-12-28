//! An address book for the tests.

use super::{Contact, Refused};

pub(super) const AVAILABLE: bool = true;

pub(super) fn allowed() -> bool {
    false
}

pub(super) async fn read() -> Result<Vec<Contact>, Refused> {
    let contact = |name: &str, phone: &str| Contact { name: name.to_owned(), phone: phone.to_owned() };
    Ok(vec![contact("Chị Hoa", "091 234 56 78"), contact("Tổng đài", "113")])
}
