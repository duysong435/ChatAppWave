//! One file per page.

mod account;
mod auth;
mod chats;
mod details;
mod friends;
mod pick_friends;
mod room;
mod security;

pub(crate) use account::account;
pub(crate) use auth::auth;
pub(crate) use chats::chats;
pub(crate) use details::details;
pub(crate) use friends::friends;
pub(crate) use pick_friends::pick_friends;
pub(crate) use room::room;
pub(crate) use security::security;
