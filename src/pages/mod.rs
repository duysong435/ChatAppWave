//! One file per page.

mod account;
mod auth;
mod chats;
mod details;
mod devices;
mod files;
mod friends;
mod home;
mod pick_friends;
mod picture;
mod recover;
mod room;
mod search;
mod security;

use account::{account, edit_button};
pub(crate) use account::{profile, theme_choice};
pub(crate) use auth::auth;
use chats::chats;
pub(crate) use details::details;
pub(crate) use devices::devices;
pub(crate) use files::files;
use friends::friends;
pub(crate) use friends::{blocked, from_contacts};
pub(crate) use home::home;
pub(crate) use pick_friends::pick_friends;
pub(crate) use picture::picture;
pub(crate) use room::room;
pub(crate) use search::search;
pub(crate) use security::security;
