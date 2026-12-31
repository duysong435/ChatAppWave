//! Where nothing has to be asked for. In the tests the system asks, unless there is
//! a file `asks-no-more`.

use super::Need;

pub(super) fn shows(_: Need) -> bool {
    !(cfg!(test) && nsh_core::prelude::data_dir().is_some_and(|dir| dir.join("asks-no-more").exists()))
}
