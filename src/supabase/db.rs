//! The tables and functions of `supabase/migrations`.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::http::{self, ApiError};

/// How many messages one page of history has.
pub(crate) const PAGE: usize = 50;

/// A message with its sender's name, for people no longer in the group.
const MESSAGE: &str = "select=*,sender:profiles!sender_id(display_name)";

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct Profile {
    pub(crate) id: String,
    pub(crate) username: String,
    pub(crate) display_name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Relation {
    Friend,
    /// They asked.
    Incoming,
    /// The user asked.
    Outgoing,
    Blocked,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct Person {
    #[serde(flatten)]
    pub(crate) profile: Profile,
    pub(crate) state: Relation,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Conversation {
    pub(crate) id: String,
    pub(crate) is_group: bool,
    pub(crate) title: String,
    pub(crate) is_owner: bool,
    pub(crate) member_count: i64,
    /// The other person, in a chat of two.
    pub(crate) peer_id: Option<String>,
    pub(crate) peer_read_seq: Option<i64>,
    pub(crate) last_body: Option<String>,
    pub(crate) last_deleted: bool,
    pub(crate) last_sender_id: Option<String>,
    pub(crate) last_sender_name: Option<String>,
    pub(crate) last_at: String,
    /// Up to 100.
    pub(crate) unread: i64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct Member {
    pub(crate) is_owner: bool,
    pub(crate) profile: Profile,
}

/// A stored message.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Row {
    pub(crate) id: String,
    pub(crate) seq: i64,
    pub(crate) conversation_id: String,
    pub(crate) sender_id: String,
    pub(crate) body: String,
    pub(crate) created_at: String,
    #[serde(default)]
    pub(crate) deleted_at: Option<String>,
    /// The message this one answers.
    #[serde(default)]
    pub(crate) reply_to: Option<String>,
    #[serde(default)]
    pub(crate) sender: Option<Sender>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Sender {
    pub(crate) display_name: String,
}

/// Calls a function that answers nothing.
async fn call(token: &str, function: &str, body: Value) -> Result<(), ApiError> {
    http::post_text(&format!("/rest/v1/rpc/{function}"), Some(token), &body).await.map(drop)
}

// --- People -----------------------------------------------------------------

/// Friends, requests and blocked people, by name.
pub(crate) async fn people(token: &str) -> Result<Vec<Person>, ApiError> {
    http::post("/rest/v1/rpc/list_people", Some(token), &json!({})).await
}

/// Users whose name starts with `prefix`, which holds only `[a-z0-9_]`.
pub(crate) async fn find_users(token: &str, prefix: &str) -> Result<Vec<Profile>, ApiError> {
    let path = format!(
        "/rest/v1/profiles?select=id,username,display_name&username=like.{prefix}*&order=username&limit=20"
    );
    http::get(&path, token).await
}

pub(crate) async fn profile(token: &str, user_id: &str) -> Result<Option<Profile>, ApiError> {
    let path = format!("/rest/v1/profiles?select=id,username,display_name&id=eq.{user_id}");
    let found: Vec<Profile> = http::get(&path, token).await?;
    Ok(found.into_iter().next())
}

pub(crate) async fn rename_self(token: &str, user_id: &str, name: &str) -> Result<(), ApiError> {
    let path = format!("/rest/v1/profiles?id=eq.{user_id}");
    http::change("PATCH", &path, token, &json!({ "display_name": name })).await
}

/// Deletes the account of a session begun by password minutes ago.
pub(crate) async fn delete_account(token: &str) -> Result<(), ApiError> {
    call(token, "delete_account", json!({})).await
}

/// Asks to be friends, or accepts their request.
pub(crate) async fn add_friend(token: &str, user_id: &str) -> Result<(), ApiError> {
    call(token, "add_friend", json!({ "p_user_id": user_id })).await
}

/// Ends a friendship, declines a request or takes one back.
pub(crate) async fn remove_friend(token: &str, user_id: &str) -> Result<(), ApiError> {
    call(token, "remove_friend", json!({ "p_user_id": user_id })).await
}

pub(crate) async fn set_blocked(token: &str, user_id: &str, blocked: bool) -> Result<(), ApiError> {
    call(token, "set_blocked", json!({ "p_user_id": user_id, "p_blocked": blocked })).await
}

// --- Devices ----------------------------------------------------------------

/// Notifies this device of the user's messages from now on.
pub(crate) async fn register_device(token: &str, device: &str) -> Result<(), ApiError> {
    call(token, "register_device", json!({ "p_token": device })).await
}

pub(crate) async fn unregister_device(token: &str, device: &str) -> Result<(), ApiError> {
    call(token, "unregister_device", json!({ "p_token": device })).await
}

// --- Conversations ----------------------------------------------------------

pub(crate) async fn conversations(token: &str) -> Result<Vec<Conversation>, ApiError> {
    http::post("/rest/v1/rpc/list_conversations", Some(token), &json!({})).await
}

pub(crate) async fn start_direct_chat(token: &str, user_id: &str) -> Result<String, ApiError> {
    let body = json!({ "p_user_id": user_id });
    http::post("/rest/v1/rpc/start_direct_chat", Some(token), &body).await
}

pub(crate) async fn create_group(
    token: &str,
    title: &str,
    user_ids: &[String],
) -> Result<String, ApiError> {
    let body = json!({ "p_title": title, "p_user_ids": user_ids });
    http::post("/rest/v1/rpc/create_group", Some(token), &body).await
}

pub(crate) async fn members(token: &str, conversation: &str) -> Result<Vec<Member>, ApiError> {
    let path = format!(
        "/rest/v1/conversation_members?conversation_id=eq.{conversation}&select=is_owner,profile:profiles(id,username,display_name)&order=joined_at,user_id"
    );
    http::get(&path, token).await
}

pub(crate) async fn add_members(
    token: &str,
    conversation: &str,
    user_ids: &[String],
) -> Result<(), ApiError> {
    let body = json!({ "p_conversation_id": conversation, "p_user_ids": user_ids });
    call(token, "add_group_members", body).await
}

/// Takes somebody out of a group; the user themselves: leaves it.
pub(crate) async fn remove_member(
    token: &str,
    conversation: &str,
    user_id: &str,
) -> Result<(), ApiError> {
    let body = json!({ "p_conversation_id": conversation, "p_user_id": user_id });
    call(token, "remove_group_member", body).await
}

pub(crate) async fn rename_group(
    token: &str,
    conversation: &str,
    title: &str,
) -> Result<(), ApiError> {
    let body = json!({ "p_conversation_id": conversation, "p_title": title });
    call(token, "rename_group", body).await
}

pub(crate) async fn mark_read(token: &str, conversation: &str, seq: i64) -> Result<(), ApiError> {
    call(token, "mark_read", json!({ "p_conversation_id": conversation, "p_seq": seq })).await
}

// --- Messages ---------------------------------------------------------------

/// The newest page, or the one before message `before`. Newest first.
pub(crate) async fn messages_before(
    token: &str,
    conversation: &str,
    before: Option<i64>,
) -> Result<Vec<Row>, ApiError> {
    let before = before.map(|seq| format!("&seq=lt.{seq}")).unwrap_or_default();
    let path = format!(
        "/rest/v1/messages?conversation_id=eq.{conversation}{before}&order=seq.desc&limit={PAGE}&{MESSAGE}"
    );
    http::get(&path, token).await
}

/// A page of what came after message `after`. Oldest first.
pub(crate) async fn messages_after(
    token: &str,
    conversation: &str,
    after: i64,
) -> Result<Vec<Row>, ApiError> {
    let path = format!(
        "/rest/v1/messages?conversation_id=eq.{conversation}&seq=gt.{after}&order=seq.asc&limit={PAGE}&{MESSAGE}"
    );
    http::get(&path, token).await
}

/// Messages by id; those gone or not readable are left out.
pub(crate) async fn messages_by_id(token: &str, ids: &[String]) -> Result<Vec<Row>, ApiError> {
    http::get(&format!("/rest/v1/messages?id=in.({})&{MESSAGE}", ids.join(",")), token).await
}

/// The messages taken back last.
pub(crate) async fn recalled(token: &str, conversation: &str) -> Result<Vec<Row>, ApiError> {
    let path = format!(
        "/rest/v1/messages?conversation_id=eq.{conversation}&deleted_at=not.is.null&order=deleted_at.desc&limit={PAGE}&{MESSAGE}"
    );
    http::get(&path, token).await
}

/// Sends a message; the same `id` again returns the one already stored.
pub(crate) async fn send_message(
    token: &str,
    id: &str,
    conversation: &str,
    body: &str,
    reply_to: Option<&str>,
) -> Result<Row, ApiError> {
    let body = json!({
        "p_id": id, "p_conversation_id": conversation, "p_body": body, "p_reply_to": reply_to,
    });
    http::post("/rest/v1/rpc/send_message", Some(token), &body).await
}

pub(crate) async fn recall_message(token: &str, id: &str) -> Result<(), ApiError> {
    call(token, "recall_message", json!({ "p_id": id })).await
}
