//! The user's own profile, as the server has it.

use nsh_core::prelude::*;

use crate::{
    people, session,
    supabase::{
        ApiError,
        db::{self, Profile},
    },
};

#[derive(Clone, Default)]
struct Me(Option<Profile>);

pub(super) async fn refresh() -> Result<(), ApiError> {
    let token = session::token().await?;
    if let Some(me) = db::profile(&token, &session::user_id()).await? {
        people::learn_pictures(std::iter::once((me.id.clone(), me.avatar_path.clone())));
        global::<Me>().set(Me(Some(me)));
    }
    Ok(())
}

/// Empty until loaded, and for an account signed out of.
fn read(what: impl Fn(&Profile) -> &String) -> String {
    let user = session::user_id();
    global::<Me>()
        .with(|me| me.0.as_ref().filter(|me| me.id == user).map(|me| what(me).clone()))
        .unwrap_or_default()
}

pub(super) fn name() -> String {
    read(|me| &me.display_name)
}

pub(super) fn username() -> String {
    read(|me| &me.username)
}
