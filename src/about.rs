//! What people say of themselves on their pages: a few words, and a cover.

use std::collections::HashMap;

use nsh_core::{picker::PickedFile, prelude::*};

use crate::{
    people, session,
    supabase::{
        ApiError,
        db::{self, About},
        storage::{self, Bucket},
    },
};

#[derive(Clone, Default)]
struct Known(HashMap<String, About>);

fn state() -> Signal<Known> {
    global::<Known>()
}

pub(crate) fn reset() {
    state().set(Known::default());
}

/// `None` until loaded.
pub(crate) fn of(user: &str) -> Option<About> {
    state().with(|known| known.0.get(user).cloned())
}

pub(crate) async fn refresh(user: &str) -> Result<(), ApiError> {
    let Some(about) = db::about(&session::token().await?, user).await? else {
        return Ok(());
    };
    if session::signed_in() {
        people::learn_pictures(std::iter::once((about.id.clone(), about.avatar_path.clone())));
        state().update(|known| {
            known.0.insert(about.id.clone(), about);
        });
    }
    Ok(())
}

/// Changes what is known of the user, if anything is.
fn change(change: impl FnOnce(&mut About)) {
    state().update(|known| {
        if let Some(about) = known.0.get_mut(&session::user_id()) {
            change(about);
        }
    });
}

pub(crate) async fn set_bio(bio: &str) -> Result<(), ApiError> {
    db::set_bio(&session::token().await?, &session::user_id(), bio).await?;
    change(|about| bio.clone_into(&mut about.bio));
    Ok(())
}

/// Shows a new cover on the user's page, or none, and deletes the old one.
pub(crate) async fn set_cover(file: Option<PickedFile>) -> Result<(), ApiError> {
    let token = session::token().await?;
    let me = session::user_id();
    let old = untracked(|| of(&me)).and_then(|about| about.cover_path);
    let new = match file {
        Some(file) => {
            let path = format!("{me}/{}", uuid::Uuid::new_v4());
            let bytes = file.data.bytes().to_vec();
            storage::upload(&token, Bucket::Avatars, &path, &file.mime, bytes).await?;
            Some(path)
        }
        None => None,
    };
    db::set_cover(&token, &me, new.as_deref()).await?;
    change(|about| about.cover_path = new);
    if let Some(old) = old
        && let Err(error) = storage::delete(&token, Bucket::Avatars, &[old]).await
    {
        log::warn!("the old cover stays: {error:?}");
    }
    Ok(())
}
