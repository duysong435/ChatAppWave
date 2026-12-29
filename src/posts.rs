//! Posts on people's pages and in the feed, as far as they were looked at. They are not kept
//! on the device, but for their pictures.

use std::collections::HashMap;

use nsh_core::prelude::*;

use crate::{
    media, session,
    supabase::{
        ApiError,
        posts::{self as server, Audience, PAGE, Picture, Post},
        storage::{self, Bucket},
    },
};

/// Whose posts.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Of {
    /// One person's, by id: their page.
    One(String),
    /// The user's and their friends': the feed.
    Friends,
}

/// Posts that are here, the latest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Wall {
    pub(crate) ids: Vec<String>,
    /// Whether the server has older ones.
    pub(crate) more: bool,
}

#[derive(Clone, Default)]
struct Posts {
    known: HashMap<String, Post>,
    walls: HashMap<Of, Wall>,
}

fn state() -> Signal<Posts> {
    global::<Posts>()
}

pub(crate) fn reset() {
    state().set(Posts::default());
}

/// `None` until loaded (tracked where it is read).
pub(crate) fn wall(of: &Of) -> Option<Wall> {
    state().with(|posts| posts.walls.get(of).cloned())
}

/// One post, if it is here (tracked where it is read).
pub(crate) fn post(id: &str) -> Option<Post> {
    state().with(|posts| posts.known.get(id).cloned())
}

/// Loads the latest posts again.
pub(crate) async fn refresh(of: &Of) -> Result<(), ApiError> {
    load(of, None).await
}

/// Loads the posts before those that are here.
pub(crate) async fn load_more(of: &Of) -> Result<(), ApiError> {
    let last = untracked(|| wall(of)?.ids.last().and_then(|id| post(id)));
    load(of, last).await
}

async fn load(of: &Of, after: Option<Post>) -> Result<(), ApiError> {
    let token = session::token().await?;
    let found = match of {
        Of::One(user) => server::list(&token, user, after.as_ref()).await?,
        Of::Friends => server::feed(&token, after.as_ref()).await?,
    };
    if !session::signed_in() {
        return Ok(());
    }
    state().update(|posts| {
        let wall = posts.walls.entry(of.clone()).or_default();
        if after.is_none() {
            wall.ids.clear();
        }
        wall.more = found.len() == PAGE;
        for post in found {
            if !wall.ids.contains(&post.id) {
                wall.ids.push(post.id.clone());
            }
            posts.known.insert(post.id.clone(), post);
        }
    });
    Ok(())
}

/// Puts a new post on the user's page. After a failure the same call goes on:
/// what the server has already stays as it is.
pub(crate) async fn publish(id: &str, body: &str, pictures: &[Picture], audience: Audience) -> Result<(), ApiError> {
    let me = session::user_id();
    for picture in pictures {
        media::upload(&session::token().await?, &picture.file(&me)).await?;
    }
    server::create(&session::token().await?, id, body, pictures, audience).await?;
    refresh_after().await;
    Ok(())
}

pub(crate) async fn edit(id: &str, body: &str, audience: Audience) -> Result<(), ApiError> {
    server::edit(&session::token().await?, id, body, audience).await?;
    refresh_after().await;
    Ok(())
}

/// What was asked for is done: that the page could not be loaded is no reason
/// to ask again. Lists nobody looked at load when somebody does.
async fn refresh_after() {
    for of in [Of::One(session::user_id()), Of::Friends] {
        if untracked(|| wall(&of)).is_some()
            && let Err(error) = refresh(&of).await
        {
            log::warn!("a list of posts is not up to date: {error:?}");
        }
    }
}

/// Deletes the user's post, and its pictures.
pub(crate) async fn delete(post: &Post) -> Result<(), ApiError> {
    let token = session::token().await?;
    match server::delete(&token, &post.id).await {
        // Another device did it.
        Err(error) if error.is("CW005") => {}
        other => other?,
    }
    let files: Vec<String> = post.pictures.iter().map(|picture| picture.file(&post.author_id).path).collect();
    // The server names those that stay as lost, a day later.
    if !files.is_empty()
        && let Err(error) = storage::delete(&token, Bucket::Media, &files).await
    {
        log::warn!("the pictures of a post stay for now: {error:?}");
    }
    post.pictures.iter().for_each(|picture| media::forget(&picture.id));
    state().update(|posts| {
        posts.known.remove(&post.id);
        posts.walls.values_mut().for_each(|wall| wall.ids.retain(|id| *id != post.id));
    });
    Ok(())
}

/// Likes a post, or no longer. It shows at once, and is taken back if the
/// server says no.
pub(crate) async fn like(id: &str, liked: bool) -> Result<(), ApiError> {
    show_like(id, liked);
    let done = async { server::like(&session::token().await?, id, liked).await }.await;
    if done.is_err() {
        show_like(id, !liked);
    }
    done
}

fn show_like(id: &str, liked: bool) {
    change(id, |post| {
        if post.liked != liked {
            post.liked = liked;
            post.likes += if liked { 1 } else { -1 };
        }
    });
}

/// The comments of a post are these many; the server gives the last 200.
pub(crate) fn count_comments(id: &str, comments: usize) {
    if comments >= 200 {
        return;
    }
    change(id, |post| post.comments = i64::try_from(comments).unwrap_or(i64::MAX));
}

fn change(id: &str, change: impl FnOnce(&mut Post)) {
    state().update(|posts| {
        if let Some(post) = posts.known.get_mut(id) {
            change(post);
        }
    });
}
