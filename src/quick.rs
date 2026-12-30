//! Messages the user keeps ready, each under a short name typed after a "/".
//! The server keeps them, for all their devices; nobody else sees them.

use nsh_core::prelude::*;

use crate::{
    session,
    supabase::{
        ApiError,
        quick::{self, Quick},
    },
};

/// As many as the server takes.
pub(crate) const MAX: usize = 50;
pub(crate) const LONGEST_NAME: u32 = 20;
pub(crate) const LONGEST: u32 = 2000;

/// `None` until they were fetched.
#[derive(Clone, Default)]
struct Kept(Option<Vec<Quick>>);

fn state() -> Signal<Kept> {
    global::<Kept>()
}

pub(crate) fn reset() {
    state().set(Kept::default());
}

/// By name (tracked); `None` while they are not known.
pub(crate) fn all() -> Option<Vec<Quick>> {
    state().with(|kept| kept.0.clone())
}

pub(crate) fn find(name: &str) -> Option<Quick> {
    all()?.into_iter().find(|quick| quick.name == name)
}

pub(crate) async fn refresh() -> Result<(), ApiError> {
    let list = quick::mine(&session::token().await?).await?;
    if session::signed_in() {
        state().set(Kept(Some(list)));
    }
    Ok(())
}

pub(crate) async fn save(quick: Quick, was: Option<String>) -> Result<(), ApiError> {
    quick::save(&session::token().await?, &quick, was.as_deref()).await?;
    refresh().await
}

pub(crate) async fn delete(name: &str) -> Result<(), ApiError> {
    quick::delete(&session::token().await?, name).await?;
    refresh().await
}

/// What is typed as a name, as the server takes it.
pub(crate) fn as_name(typed: &str) -> String {
    typed.to_lowercase().chars().filter(|c| !c.is_whitespace() && *c != '/').collect()
}

/// The begun name, where a message is nothing but a "/" and that.
pub(crate) fn begun(draft: &str) -> Option<String> {
    let rest = draft.strip_prefix('/')?;
    let one_word = !rest.contains(|c: char| c.is_whitespace() || c == '/');
    one_word.then(|| rest.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_slash_and_a_word_ask_for_one() {
        assert_eq!(begun("/ST").as_deref(), Some("st"));
        assert_eq!(begun("/").as_deref(), Some(""));
        assert!(["st", "/st k", "//x", "a/b", ""].iter().all(|draft| begun(draft).is_none()));
        assert_eq!(as_name("/Số TK"), "sốtk");
    }
}
