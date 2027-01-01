//! Posts on people's pages: `supabase/migrations/20261230130000_posts.sql` and
//! `20261230140000_feed.sql`.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{
    ApiError,
    db::{Attachment, Kind},
    http,
};

/// The posts one answer holds at most.
pub(crate) const PAGE: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Audience {
    Friends,
    /// The author alone.
    Me,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Picture {
    pub(crate) id: String,
    /// In pixels.
    pub(crate) width: u32,
    pub(crate) height: u32,
}

impl Picture {
    /// Its file, kept and fetched as those of messages are.
    pub(crate) fn file(&self, author: &str) -> Attachment {
        Attachment {
            kind: Kind::Image,
            path: format!("{author}/{}", self.id),
            name: "anh.jpg".to_owned(),
            size: 0.0,
            mime: "image/jpeg".to_owned(),
            width: Some(f64::from(self.width)),
            height: Some(f64::from(self.height)),
            duration: None,
            key: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct Post {
    pub(crate) id: String,
    pub(crate) author_id: String,
    pub(crate) body: String,
    pub(crate) pictures: Vec<Picture>,
    pub(crate) audience: Audience,
    pub(crate) created_at: String,
    pub(crate) edited_at: Option<String>,
    pub(crate) likes: i64,
    /// Whether the user likes it.
    pub(crate) liked: bool,
    pub(crate) comments: i64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct Comment {
    pub(crate) id: String,
    pub(crate) body: String,
    pub(crate) created_at: String,
    pub(crate) author_id: String,
    pub(crate) display_name: String,
    pub(crate) avatar_path: Option<String>,
}

/// The posts of `user` that the caller may see, the latest first: those before
/// `after`, the last one there is already.
pub(crate) async fn list(token: &str, user: &str, after: Option<&Post>) -> Result<Vec<Post>, ApiError> {
    let body = json!({
        "p_user_id": user,
        "p_before": after.map(|post| &post.created_at),
        "p_before_id": after.map(|post| &post.id),
    });
    http::post("/rest/v1/rpc/list_posts", Some(token), &body).await
}

/// As [`list`], the posts of the caller and of all their friends.
pub(crate) async fn feed(token: &str, after: Option<&Post>) -> Result<Vec<Post>, ApiError> {
    let body = json!({ "p_before": after.map(|post| &post.created_at), "p_before_id": after.map(|post| &post.id) });
    http::post("/rest/v1/rpc/list_feed", Some(token), &body).await
}

/// The pictures are uploaded already.
pub(crate) async fn create(
    token: &str,
    id: &str,
    body: &str,
    pictures: &[Picture],
    audience: Audience,
) -> Result<(), ApiError> {
    let body = json!({ "p_id": id, "p_body": body, "p_pictures": pictures, "p_audience": audience });
    call(token, "create_post", body).await
}

pub(crate) async fn edit(token: &str, id: &str, body: &str, audience: Audience) -> Result<(), ApiError> {
    call(token, "edit_post", json!({ "p_id": id, "p_body": body, "p_audience": audience })).await
}

pub(crate) async fn delete(token: &str, id: &str) -> Result<(), ApiError> {
    call(token, "delete_post", json!({ "p_id": id })).await
}

pub(crate) async fn like(token: &str, id: &str, liked: bool) -> Result<(), ApiError> {
    call(token, "like_post", json!({ "p_id": id, "p_liked": liked })).await
}

/// The last ones, the first of them first.
pub(crate) async fn comments(token: &str, post: &str) -> Result<Vec<Comment>, ApiError> {
    http::post("/rest/v1/rpc/post_comments", Some(token), &json!({ "p_post_id": post })).await
}

/// `id` is new, and the same when the comment is tried again.
pub(crate) async fn comment(token: &str, id: &str, post: &str, body: &str) -> Result<(), ApiError> {
    call(token, "comment_post", json!({ "p_id": id, "p_post_id": post, "p_body": body })).await
}

pub(crate) async fn delete_comment(token: &str, id: &str) -> Result<(), ApiError> {
    call(token, "delete_comment", json!({ "p_id": id })).await
}

/// Reports a post or a comment.
pub(crate) async fn report(token: &str, id: &str, reason: &str) -> Result<(), ApiError> {
    call(token, "report_post", json!({ "p_id": id, "p_reason": reason })).await
}

/// Calls a function that answers nothing.
async fn call(token: &str, function: &str, body: Value) -> Result<(), ApiError> {
    http::post_text(&format!("/rest/v1/rpc/{function}"), Some(token), &body).await.map(drop)
}
