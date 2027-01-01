//! The Supabase client: auth, database and realtime. Knows nothing of the UI.

pub(crate) mod auth;
pub(crate) mod clear;
pub(crate) mod db;
pub(crate) mod factors;
pub(crate) mod hidden;
mod http;
pub(crate) mod invites;
pub(crate) mod labels;
pub(crate) mod marks;
pub(crate) mod moments;
pub(crate) mod nearby;
pub(crate) mod phones;
pub(crate) mod posts;
pub(crate) mod quick;
pub(crate) mod realtime;
pub(crate) mod secret;
pub(crate) mod sessions;
pub(crate) mod snaps;
pub(crate) mod stickers;
pub(crate) mod storage;
pub(crate) mod strangers;

pub(crate) use http::ApiError;
