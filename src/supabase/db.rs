//! The tables and functions of `supabase/migrations`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{
    clear::Ask,
    http::{self, ApiError},
    strangers::Request,
};

/// How many messages one page of history has.
pub(crate) const PAGE: usize = 50;
pub(crate) const LONG_PAGE: usize = 500;
const CHANGES: usize = 200;

/// A message with its sender's name, for people no longer in the group.
/// The text is stored encrypted: `message_text` opens it for who may read it.
const MESSAGE: &str = "select=id,seq,conversation_id,sender_id,body:message_text,created_at,deleted_at,reply_to,reactions,attachment,is_event,edited_at,forwarded,expires_at,poll,votes,picked:my_choices,answer:quiz_answer,mentions,reminder,album,sticker,once,opened,sender:profiles!sender_id(display_name)";

const PROFILE: &str = "id,username,display_name,avatar_path";

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct Profile {
    pub(crate) id: String,
    pub(crate) username: String,
    pub(crate) display_name: String,
    #[serde(default)]
    pub(crate) avatar_path: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Kind {
    Image,
    File,
    Voice,
}

/// The file of a message.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Attachment {
    pub(crate) kind: Kind,
    /// "<conversation>/<message>".
    pub(crate) path: String,
    pub(crate) name: String,
    /// In bytes.
    pub(crate) size: f64,
    pub(crate) mime: String,
    /// Of a picture or a video, in pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) height: Option<f64>,
    /// Of a voice message or a video, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) duration: Option<f64>,
    /// What opens its bytes, in a secret chat. The server never has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) key: Option<String>,
}

/// The name of a picture that is a sticker, by which the server knows it too.
pub(crate) const STICKER: &str = "wave-sticker.png";
/// How the name of a round video begins, by which the server knows it too. An
/// app from before them shows an ordinary video.
pub(crate) const ROUND: &str = "wave-round.";

impl Attachment {
    pub(crate) fn message_id(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or_default()
    }

    pub(crate) fn is_sticker(&self) -> bool {
        self.kind == Kind::Image && self.name == STICKER
    }

    /// Whether it is a file the app plays: a video some app looked into.
    pub(crate) fn is_video(&self) -> bool {
        self.kind == Kind::File && self.mime.starts_with("video/") && self.width.is_some()
    }

    /// Whether it is a video that shows as a circle and plays in the chat.
    pub(crate) fn is_round(&self) -> bool {
        self.is_video() && self.name.starts_with(ROUND)
    }
}

/// What a poll allows. Its words are the message's text: the question, then an
/// option on each line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Poll {
    /// Whether several options may be chosen.
    pub(crate) multiple: bool,
    #[serde(default)]
    pub(crate) closed: bool,
    /// When it ends by itself, in seconds since 1970.
    #[serde(default)]
    pub(crate) until: Option<i64>,
    /// Nobody learns who chose what.
    #[serde(default)]
    pub(crate) hidden: bool,
    /// One option is right, and nobody answers twice.
    #[serde(default)]
    pub(crate) quiz: bool,
    /// The right one of a quiz: the server tells it to who has answered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) answer: Option<usize>,
}

impl Poll {
    pub(crate) fn is_over(self) -> bool {
        self.closed || self.until.is_some_and(|until| until <= chrono::Utc::now().timestamp())
    }
}

/// A message in one line, as the server's lists say it.
pub(crate) fn summary(body: &str, attachment: Option<&Attachment>, poll: Option<Poll>) -> String {
    if poll.is_some() {
        return format!("📊 {}", body.lines().next().unwrap_or_default());
    }
    match attachment {
        None => body.to_owned(),
        Some(sticker) if sticker.is_sticker() => "Sticker".to_owned(),
        Some(Attachment { kind: Kind::Image, .. }) if body.is_empty() => tr!("📷 Ảnh").to_owned(),
        Some(Attachment { kind: Kind::Image, .. }) => format!("📷 {body}"),
        Some(Attachment { kind: Kind::Voice, .. }) => tr!("🎤 Tin thoại").to_owned(),
        Some(video) if video.is_round() => tr!("🎬 Video tròn").to_owned(),
        Some(video) if video.is_video() => "🎬 Video".to_owned(),
        Some(Attachment { kind: Kind::File, name, .. }) => format!("📎 {name}"),
    }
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
    #[serde(default)]
    pub(crate) peer_avatar: Option<String>,
    pub(crate) last_body: Option<String>,
    pub(crate) last_deleted: bool,
    pub(crate) last_sender_id: Option<String>,
    pub(crate) last_sender_name: Option<String>,
    pub(crate) last_at: String,
    /// Up to 100.
    pub(crate) unread: i64,
    #[serde(default)]
    pub(crate) muted: bool,
    /// None while muted: until turned on again.
    #[serde(default)]
    pub(crate) muted_until: Option<String>,
    /// Whether the last message is a line about the group.
    #[serde(default)]
    pub(crate) last_event: bool,
    /// Whether the user helps the owner of the group.
    #[serde(default)]
    pub(crate) is_admin: bool,
    /// The group's picture.
    #[serde(default)]
    pub(crate) avatar_path: Option<String>,
    #[serde(default)]
    pub(crate) description: String,
    #[serde(flatten)]
    pub(crate) rules: Rules,
    /// What the user may do in the group, where it is not as its rules say.
    #[serde(flatten)]
    pub(crate) rights: Rights,
    #[serde(default)]
    pub(crate) pinned_id: Option<String>,
    /// The user's messages to themselves.
    #[serde(default)]
    pub(crate) is_saved: bool,
    /// Kept on top of the list by the user.
    #[serde(default)]
    pub(crate) pinned: bool,
    /// Put away by the user.
    #[serde(default)]
    pub(crate) archived: bool,
    /// After how many seconds new messages delete themselves.
    #[serde(default)]
    pub(crate) expire_after: Option<u32>,
    /// An unread message names the user.
    #[serde(default)]
    pub(crate) mentioned: bool,
    /// The name of its colors.
    #[serde(default)]
    pub(crate) theme: Option<String>,
    /// How many wait for the user to let them into the group.
    #[serde(default)]
    pub(crate) join_requests: i64,
    /// Set while one of a chat of two is a stranger to the other.
    #[serde(default)]
    pub(crate) request: Option<Request>,
    /// Messages up to this number are deleted, at least for the user.
    #[serde(default)]
    pub(crate) cleared_seq: i64,
    /// Whether the other one can bring some of them back.
    #[serde(default)]
    pub(crate) can_restore: bool,
    /// What the user asked of the other one, who has not said yes.
    #[serde(default)]
    pub(crate) my_ask: Option<Ask>,
    /// They said no.
    #[serde(default)]
    pub(crate) my_ask_declined: bool,
    /// What the other one asks of the user.
    #[serde(default)]
    pub(crate) their_ask: Option<Ask>,
    /// The public keys of both by their id, in a secret chat.
    #[serde(default)]
    pub(crate) secret_keys: Option<BTreeMap<String, String>>,
    #[serde(default)]
    pub(crate) last_id: Option<String>,
}

/// What a group lets its ordinary members do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Rules {
    #[serde(default = "yes")]
    pub(crate) members_add: bool,
    #[serde(default = "yes")]
    pub(crate) members_write: bool,
    /// Its name, picture, description and pinned message.
    #[serde(default)]
    pub(crate) members_edit: bool,
}

fn yes() -> bool {
    true
}

/// What the owner of a group set for one member; `None`: as the group's rule.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(crate) struct Rights {
    #[serde(default)]
    pub(crate) may_add: Option<bool>,
    #[serde(default)]
    pub(crate) may_edit: Option<bool>,
}

impl Rights {
    pub(crate) fn add(self, rules: Rules) -> bool {
        self.may_add.unwrap_or(rules.members_add)
    }

    pub(crate) fn edit(self, rules: Rules) -> bool {
        self.may_edit.unwrap_or(rules.members_edit)
    }
}

impl Conversation {
    pub(crate) fn leads(&self) -> bool {
        self.is_owner || self.is_admin
    }

    pub(crate) fn can_add(&self) -> bool {
        self.is_group && (self.leads() || self.rights.add(self.rules))
    }

    pub(crate) fn can_write(&self) -> bool {
        if self.is_group {
            return self.leads() || self.rules.members_write;
        }
        !matches!(self.request, Some(Request::Received | Request::Closed))
    }

    pub(crate) fn can_edit(&self) -> bool {
        self.is_group && (self.leads() || self.rights.edit(self.rules))
    }

    /// Whether the user deleted it, and nothing came since: lists leave it out.
    pub(crate) fn is_cleared(&self) -> bool {
        self.cleared_seq > 0 && self.last_sender_id.is_none() && self.their_ask.is_none()
    }

    pub(crate) fn can_pin(&self) -> bool {
        !self.is_group || self.can_edit()
    }

    /// Its timer and theme, which are everyone's.
    pub(crate) fn can_set_up(&self) -> bool {
        !self.is_group || self.can_edit()
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct Member {
    pub(crate) is_owner: bool,
    #[serde(default)]
    pub(crate) is_admin: bool,
    #[serde(flatten)]
    pub(crate) rights: Rights,
    /// A word or two about them, which everybody in the group sees.
    #[serde(default)]
    pub(crate) tag: Option<String>,
    /// What the group asks of all of them.
    #[serde(default)]
    pub(crate) group: Pace,
    pub(crate) profile: Profile,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
pub(crate) struct Pace {
    /// How long an ordinary member waits between two messages; 0: not at all.
    #[serde(default)]
    pub(crate) slow_seconds: u32,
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
    /// Emoji by user id.
    #[serde(default)]
    pub(crate) reactions: BTreeMap<String, String>,
    #[serde(default)]
    pub(crate) attachment: Option<Attachment>,
    /// A line about the group: its sender did what the body says.
    #[serde(default)]
    pub(crate) is_event: bool,
    #[serde(default)]
    pub(crate) edited_at: Option<String>,
    #[serde(default)]
    pub(crate) forwarded: bool,
    /// Shared by pictures sent together.
    #[serde(default)]
    pub(crate) album: Option<String>,
    /// The name of the sticker it shows as.
    #[serde(default)]
    pub(crate) sticker: Option<String>,
    /// A picture that is seen once.
    #[serde(default)]
    pub(crate) once: bool,
    /// Whether the user saw it; of an own one, whether anybody did.
    #[serde(default)]
    pub(crate) opened: bool,
    /// When it deletes itself.
    #[serde(default)]
    pub(crate) expires_at: Option<String>,
    #[serde(default)]
    pub(crate) poll: Option<Poll>,
    /// The options each user chose, counted from 0.
    #[serde(default)]
    pub(crate) votes: BTreeMap<String, Vec<usize>>,
    /// What the user chose where `votes` does not say who chose what.
    #[serde(default)]
    pub(crate) picked: Option<Vec<usize>>,
    /// The right option of a quiz, once the user may know.
    #[serde(default)]
    pub(crate) answer: Option<usize>,
    /// The people it names, by id.
    #[serde(default)]
    pub(crate) mentions: Vec<String>,
    /// The user's own words, which it was time to be told of.
    #[serde(default)]
    pub(crate) reminder: bool,
    #[serde(default)]
    pub(crate) sender: Option<Sender>,
}

/// A message the server sends later.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct Scheduled {
    pub(crate) id: String,
    pub(crate) body: String,
    pub(crate) send_at: String,
    /// It could not be sent, and is not tried again.
    pub(crate) failed: bool,
    /// How often it is sent again: "day", "week", "month" or "year".
    #[serde(default)]
    pub(crate) repeats: Option<String>,
}

/// What a page says of itself.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct Preview {
    pub(crate) title: String,
    #[serde(default)]
    pub(crate) description: String,
    pub(crate) host: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Sender {
    pub(crate) display_name: String,
}

/// A friend, and how long ago they had the app open.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct Seen {
    pub(crate) user_id: String,
    pub(crate) seconds: i64,
}

/// A message a search found.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct Hit {
    pub(crate) id: String,
    pub(crate) seq: i64,
    pub(crate) conversation_id: String,
    pub(crate) sender_id: String,
    pub(crate) sender_name: String,
    pub(crate) body: String,
    pub(crate) created_at: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct Upload {
    pub(crate) bucket: String,
    pub(crate) path: String,
}

/// Somebody calling the user.
#[derive(Debug, Deserialize)]
pub(crate) struct Incoming {
    pub(crate) id: String,
    pub(crate) conversation_id: String,
    pub(crate) caller_id: String,
    pub(crate) caller_name: String,
    pub(crate) video: bool,
}

/// How a call is: "ringing", "accepted" or "ended".
#[derive(Debug, Deserialize)]
pub(crate) struct CallState {
    pub(crate) state: String,
    /// Whether a device of the other person has the call.
    #[serde(default)]
    pub(crate) rings: bool,
    pub(crate) signals: Vec<CallSignal>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct CallSignal {
    pub(crate) id: i64,
    pub(crate) kind: String,
    pub(crate) data: String,
}

/// A call in one of the user's groups.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct GroupCall {
    pub(crate) id: String,
    pub(crate) conversation_id: String,
    pub(crate) title: String,
    pub(crate) starter_name: String,
    pub(crate) video: bool,
    /// Whether it rings for the user.
    pub(crate) ringing: bool,
}

/// Who else is in a group call, and what their devices say. "on" or "ended".
#[derive(Debug, Deserialize)]
pub(crate) struct GroupCallState {
    pub(crate) state: String,
    /// Whether it rang for anybody.
    #[serde(default)]
    pub(crate) rings: bool,
    pub(crate) people: Vec<Seated>,
    pub(crate) signals: Vec<GroupSignal>,
}

/// Somebody in a group call; a seat is of one device, for one stay.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Seated {
    pub(crate) seat: i64,
    pub(crate) name: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct GroupSignal {
    pub(crate) id: i64,
    pub(crate) seat: i64,
    pub(crate) kind: String,
    pub(crate) data: String,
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

/// The user with this name. `username` as a link holds it: nothing of the filter's syntax.
pub(crate) async fn user_named(token: &str, username: &str) -> Result<Option<Profile>, ApiError> {
    let path = format!("/rest/v1/profiles?select={PROFILE}&username=eq.{username}");
    Ok(http::get::<Vec<Profile>>(&path, token).await?.pop())
}

/// Users whose name starts with `prefix`, which holds only `[a-z0-9_]`.
pub(crate) async fn find_users(token: &str, prefix: &str) -> Result<Vec<Profile>, ApiError> {
    let path = format!(
        "/rest/v1/profiles?select={PROFILE}&username=like.{prefix}*&order=username&limit=20"
    );
    http::get(&path, token).await
}

pub(crate) async fn profile(token: &str, user_id: &str) -> Result<Option<Profile>, ApiError> {
    let path = format!("/rest/v1/profiles?select={PROFILE}&id=eq.{user_id}");
    let found: Vec<Profile> = http::get(&path, token).await?;
    Ok(found.into_iter().next())
}

/// A person as their page has them.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct About {
    pub(crate) id: String,
    pub(crate) username: String,
    pub(crate) display_name: String,
    #[serde(default)]
    pub(crate) avatar_path: Option<String>,
    #[serde(default)]
    pub(crate) bio: String,
    #[serde(default)]
    pub(crate) cover_path: Option<String>,
}

/// Asks for all there is: the page still opens on a server without the later
/// columns.
pub(crate) async fn about(token: &str, user_id: &str) -> Result<Option<About>, ApiError> {
    let path = format!("/rest/v1/profiles?select=*&id=eq.{user_id}");
    let found: Vec<About> = http::get(&path, token).await?;
    Ok(found.into_iter().next())
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct Birthday {
    pub(crate) user_id: String,
    pub(crate) month: u32,
    pub(crate) day: u32,
}

/// The user's own, and their friends'.
pub(crate) async fn birthdays(token: &str) -> Result<Vec<Birthday>, ApiError> {
    http::post("/rest/v1/rpc/birthdays", Some(token), &json!({})).await
}

/// A month and a day, or none any more.
pub(crate) async fn set_birthday(token: &str, birthday: Option<(u32, u32)>) -> Result<(), ApiError> {
    let (month, day) = birthday.unzip();
    call(token, "set_birthday", json!({ "p_month": month, "p_day": day })).await
}

pub(crate) async fn set_bio(token: &str, user_id: &str, bio: &str) -> Result<(), ApiError> {
    let path = format!("/rest/v1/profiles?id=eq.{user_id}");
    http::change("PATCH", &path, token, &json!({ "bio": bio })).await
}

/// Shows the picture at `path` in `avatars` over the user's page, or none.
pub(crate) async fn set_cover(token: &str, user_id: &str, path: Option<&str>) -> Result<(), ApiError> {
    let address = format!("/rest/v1/profiles?id=eq.{user_id}");
    http::change("PATCH", &address, token, &json!({ "cover_path": path })).await
}

pub(crate) async fn rename_self(token: &str, user_id: &str, name: &str) -> Result<(), ApiError> {
    let path = format!("/rest/v1/profiles?id=eq.{user_id}");
    http::change("PATCH", &path, token, &json!({ "display_name": name })).await
}

/// Another username, by which others find the user.
pub(crate) async fn set_username(token: &str, username: &str) -> Result<(), ApiError> {
    call(token, "set_username", json!({ "p_username": username })).await
}

/// Shows the picture at `path` in `avatars`, or none.
pub(crate) async fn set_picture(token: &str, user_id: &str, path: Option<&str>) -> Result<(), ApiError> {
    let address = format!("/rest/v1/profiles?id=eq.{user_id}");
    http::change("PATCH", &address, token, &json!({ "avatar_path": path })).await
}

/// Files the user uploaded; not all at once if there are many.
pub(crate) async fn my_files(token: &str) -> Result<Vec<Upload>, ApiError> {
    http::post("/rest/v1/rpc/my_files", Some(token), &json!({})).await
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

/// Reports `user`, or this message, whose sender they are.
pub(crate) async fn report(token: &str, user: &str, message: Option<&str>, reason: &str) -> Result<(), ApiError> {
    call(token, "report", json!({ "p_user_id": user, "p_message_id": message, "p_reason": reason })).await
}

pub(crate) async fn set_blocked(token: &str, user_id: &str, blocked: bool) -> Result<(), ApiError> {
    call(token, "set_blocked", json!({ "p_user_id": user_id, "p_blocked": blocked })).await
}

/// Says that the user is here; when their friends last were.
pub(crate) async fn check_in(token: &str) -> Result<Vec<Seen>, ApiError> {
    http::post("/rest/v1/rpc/check_in", Some(token), &json!({})).await
}

/// Whether friends see when the user is here.
pub(crate) async fn activity_shown(token: &str) -> Result<bool, ApiError> {
    http::post("/rest/v1/rpc/activity_shown", Some(token), &json!({})).await
}

pub(crate) async fn set_activity_shown(token: &str, shown: bool) -> Result<(), ApiError> {
    call(token, "set_activity_shown", json!({ "p_shown": shown })).await
}

/// The names the user gave to others, by id.
pub(crate) async fn nicknames(token: &str) -> Result<Vec<(String, String)>, ApiError> {
    #[derive(Deserialize)]
    struct Nickname {
        other_id: String,
        name: String,
    }
    let list: Vec<Nickname> = http::get("/rest/v1/nicknames?select=other_id,name", token).await?;
    Ok(list.into_iter().map(|one| (one.other_id, one.name)).collect())
}

/// Calls somebody so for the user only; empty: by their own name again.
pub(crate) async fn set_nickname(token: &str, user_id: &str, name: &str) -> Result<(), ApiError> {
    call(token, "set_nickname", json!({ "p_user_id": user_id, "p_name": name })).await
}

// --- Devices ----------------------------------------------------------------

/// Notifies this device of the user's messages and calls from now on. It shows
/// calls by itself (`android/java`).
/// This app shows calls and messages by itself; `hides`: without saying whose
/// or what. `language`: that of what the server words.
pub(crate) async fn register_device(token: &str, device: &str, hides: bool, language: &str) -> Result<(), ApiError> {
    let body = json!({ "p_token": device, "p_rings": true, "p_shows": true, "p_hides": hides, "p_language": language });
    call(token, "register_device", body).await
}

pub(crate) async fn unregister_device(token: &str, device: &str) -> Result<(), ApiError> {
    call(token, "unregister_device", json!({ "p_token": device })).await
}

// --- Conversations ----------------------------------------------------------

pub(crate) async fn conversations(token: &str) -> Result<Vec<Conversation>, ApiError> {
    http::post("/rest/v1/rpc/list_conversations", Some(token), &json!({ "p_secret": true })).await
}

pub(crate) async fn start_direct_chat(token: &str, user_id: &str) -> Result<String, ApiError> {
    let body = json!({ "p_user_id": user_id });
    http::post("/rest/v1/rpc/start_direct_chat", Some(token), &body).await
}

/// The conversation of the user with themselves, made the first time.
pub(crate) async fn open_saved(token: &str) -> Result<String, ApiError> {
    http::post("/rest/v1/rpc/open_saved", Some(token), &json!({})).await
}

/// Keeps a conversation on top of the user's list, puts it away, or neither.
pub(crate) async fn mark_conversation(
    token: &str,
    conversation: &str,
    pinned: bool,
    archived: bool,
) -> Result<(), ApiError> {
    let body = json!({ "p_conversation_id": conversation, "p_pinned": pinned, "p_archived": archived });
    call(token, "mark_conversation", body).await
}

/// The colors everyone in the conversation sees; `None`: the app's own.
pub(crate) async fn set_theme(token: &str, conversation: &str, theme: Option<&str>) -> Result<(), ApiError> {
    call(token, "set_theme", json!({ "p_conversation_id": conversation, "p_theme": theme })).await
}

/// New messages delete themselves after these seconds; `None`: they stay.
pub(crate) async fn set_timer(token: &str, conversation: &str, seconds: Option<u32>) -> Result<(), ApiError> {
    call(token, "set_timer", json!({ "p_conversation_id": conversation, "p_seconds": seconds })).await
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
        "/rest/v1/conversation_members?conversation_id=eq.{conversation}&select=is_owner,is_admin,may_add,may_edit,tag,group:conversations(slow_seconds),profile:profiles({PROFILE})&order=joined_at,user_id"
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

/// Changes a group's name and description; `None` keeps what it has.
pub(crate) async fn update_group(
    token: &str,
    conversation: &str,
    title: Option<&str>,
    description: Option<&str>,
) -> Result<(), ApiError> {
    let body = json!({ "p_conversation_id": conversation, "p_title": title, "p_description": description });
    call(token, "update_group", body).await
}

/// Shows the picture at `path` in `avatars` for a group, or none.
pub(crate) async fn set_group_picture(
    token: &str,
    conversation: &str,
    path: Option<&str>,
) -> Result<(), ApiError> {
    call(token, "set_group_picture", json!({ "p_conversation_id": conversation, "p_path": path })).await
}

pub(crate) async fn set_group_rules(token: &str, conversation: &str, rules: Rules) -> Result<(), ApiError> {
    let body = json!({
        "p_conversation_id": conversation, "p_members_add": rules.members_add,
        "p_members_write": rules.members_write, "p_members_edit": rules.members_edit,
    });
    call(token, "set_group_rules", body).await
}

pub(crate) async fn set_group_admin(
    token: &str,
    conversation: &str,
    user_id: &str,
    admin: bool,
) -> Result<(), ApiError> {
    let body = json!({ "p_conversation_id": conversation, "p_user_id": user_id, "p_admin": admin });
    call(token, "set_group_admin", body).await
}

/// Sets what one member may do; `None` leaves it as it is.
pub(crate) async fn set_slow_mode(token: &str, conversation: &str, seconds: u32) -> Result<(), ApiError> {
    call(token, "set_slow_mode", json!({ "p_conversation_id": conversation, "p_seconds": seconds })).await
}

/// An empty one is taken away.
pub(crate) async fn set_member_tag(token: &str, conversation: &str, user: &str, tag: &str) -> Result<(), ApiError> {
    let body = json!({ "p_conversation_id": conversation, "p_user_id": user, "p_tag": tag });
    call(token, "set_member_tag", body).await
}

pub(crate) async fn set_member_rights(
    token: &str,
    conversation: &str,
    user_id: &str,
    rights: Rights,
) -> Result<(), ApiError> {
    let body = json!({
        "p_conversation_id": conversation, "p_user_id": user_id,
        "p_add": rights.may_add, "p_edit": rights.may_edit,
    });
    call(token, "set_member_rights", body).await
}

/// Makes somebody else the owner.
pub(crate) async fn transfer_group(token: &str, conversation: &str, user_id: &str) -> Result<(), ApiError> {
    call(token, "transfer_group", json!({ "p_conversation_id": conversation, "p_user_id": user_id })).await
}

/// Ends a group with all its messages.
pub(crate) async fn dissolve_group(token: &str, conversation: &str) -> Result<(), ApiError> {
    call(token, "dissolve_group", json!({ "p_conversation_id": conversation })).await
}

/// Keeps a message on top of its conversation, or no longer.
/// The pinned messages, the last one pinned first.
pub(crate) async fn pinned(token: &str, conversation: &str) -> Result<Vec<Hit>, ApiError> {
    http::post("/rest/v1/rpc/pinned", Some(token), &json!({ "p_conversation_id": conversation })).await
}

pub(crate) async fn pin_message(token: &str, id: &str, pinned: bool) -> Result<(), ApiError> {
    call(token, "pin_message", json!({ "p_id": id, "p_pinned": pinned })).await
}

pub(crate) async fn mark_read(token: &str, conversation: &str, seq: i64) -> Result<(), ApiError> {
    call(token, "mark_read", json!({ "p_conversation_id": conversation, "p_seq": seq })).await
}

/// Turns off the notifications of a conversation, or all, for these minutes;
/// `None`: until turned on, 0: turns them on.
pub(crate) async fn mute_for(
    token: &str,
    conversation: Option<&str>,
    minutes: Option<u32>,
) -> Result<(), ApiError> {
    call(token, "mute_for", json!({ "p_conversation_id": conversation, "p_minutes": minutes })).await
}

/// Until when all notifications are off, if they are.
pub(crate) async fn my_quiet(token: &str) -> Result<Option<Option<String>>, ApiError> {
    #[derive(Deserialize)]
    struct Quiet {
        muted_until: Option<String>,
    }
    let rows: Vec<Quiet> = http::post("/rest/v1/rpc/my_quiet", Some(token), &json!({})).await?;
    Ok(rows.into_iter().next().map(|quiet| quiet.muted_until))
}

/// Tells the others in a conversation that the user is writing.
pub(crate) async fn typing(token: &str, conversation: &str) -> Result<(), ApiError> {
    call(token, "typing", json!({ "p_conversation_id": conversation })).await
}

/// The newest messages holding `query`, in one conversation or all.
pub(crate) async fn search_messages(
    token: &str,
    query: &str,
    conversation: Option<&str>,
) -> Result<Vec<Hit>, ApiError> {
    let body = json!({ "p_query": query, "p_conversation_id": conversation });
    http::post("/rest/v1/rpc/search_messages", Some(token), &body).await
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

/// How many files of a kind a conversation has, and their size.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub(crate) struct FilesOfKind {
    pub(crate) kind: Kind,
    pub(crate) files: u64,
    pub(crate) bytes: f64,
}

/// The kinds without files are left out.
pub(crate) async fn files_summary(token: &str, conversation: &str) -> Result<Vec<FilesOfKind>, ApiError> {
    http::post("/rest/v1/rpc/files_summary", Some(token), &json!({ "p_conversation_id": conversation })).await
}

/// A page of the messages with a file of this kind, before message `before`.
/// Newest first.
pub(crate) async fn messages_with_files(
    token: &str,
    conversation: &str,
    kind: Kind,
    before: Option<i64>,
) -> Result<Vec<Row>, ApiError> {
    let kind = match kind {
        Kind::Image => "image",
        Kind::File => "file",
        Kind::Voice => "voice",
    };
    let before = before.map(|seq| format!("&seq=lt.{seq}")).unwrap_or_default();
    let path = format!(
        "/rest/v1/messages?conversation_id=eq.{conversation}&attachment=not.is.null&once=is.false&attachment-%3E%3Ekind=eq.{kind}&attachment-%3E%3Ename=neq.{STICKER}{before}&order=seq.desc&limit={PAGE}&{MESSAGE}"
    );
    http::get(&path, token).await
}

/// A page of what was done in a group: who came, who left, what was changed.
/// Newest first.
pub(crate) async fn events(token: &str, conversation: &str, before: Option<i64>) -> Result<Vec<Row>, ApiError> {
    let before = before.map(|seq| format!("&seq=lt.{seq}")).unwrap_or_default();
    let path = format!(
        "/rest/v1/messages?conversation_id=eq.{conversation}&is_event=is.true{before}&order=seq.desc&limit={PAGE}&{MESSAGE}"
    );
    http::get(&path, token).await
}

/// Messages by id; those gone or not readable are left out.
pub(crate) async fn messages_by_id(token: &str, ids: &[String]) -> Result<Vec<Row>, ApiError> {
    http::get(&format!("/rest/v1/messages?id=in.({})&{MESSAGE}", ids.join(",")), token).await
}

/// The messages from `from` until before `before`, newest first; at most
/// [`LONG_PAGE`].
pub(crate) async fn messages_between(
    token: &str,
    conversation: &str,
    from: i64,
    before: i64,
) -> Result<Vec<Row>, ApiError> {
    let path = format!(
        "/rest/v1/messages?conversation_id=eq.{conversation}&seq=gte.{from}&seq=lt.{before}&order=seq.desc&limit={LONG_PAGE}&{MESSAGE}"
    );
    http::get(&path, token).await
}

/// The first message sent at `from` or later, as its id and number.
pub(crate) async fn first_since(token: &str, conversation: &str, from: &str) -> Result<Option<(String, i64)>, ApiError> {
    #[derive(Deserialize)]
    struct First {
        id: String,
        seq: i64,
    }
    let path = format!(
        "/rest/v1/messages?conversation_id=eq.{conversation}&created_at=gte.{from}&order=created_at.asc,seq.asc&limit=1&select=id,seq"
    );
    let found: Vec<First> = http::get(&path, token).await?;
    Ok(found.into_iter().next().map(|first| (first.id, first.seq)))
}

/// The messages that changed last: taken back, or reacted to.
pub(crate) async fn changed(token: &str, conversation: &str) -> Result<Vec<Row>, ApiError> {
    let path = format!(
        "/rest/v1/messages?conversation_id=eq.{conversation}&changed_at=not.is.null&order=changed_at.desc&limit={CHANGES}&{MESSAGE}"
    );
    http::get(&path, token).await
}

/// A message to be stored.
#[derive(Debug, Serialize)]
pub(crate) struct NewMessage<'a> {
    #[serde(rename = "p_id")]
    pub(crate) id: &'a str,
    #[serde(rename = "p_conversation_id")]
    pub(crate) conversation: &'a str,
    #[serde(rename = "p_body")]
    pub(crate) body: &'a str,
    #[serde(rename = "p_reply_to")]
    pub(crate) reply_to: Option<&'a str>,
    #[serde(rename = "p_attachment")]
    pub(crate) attachment: Option<&'a Attachment>,
    #[serde(rename = "p_forwarded")]
    pub(crate) forwarded: bool,
    #[serde(rename = "p_poll")]
    pub(crate) poll: Option<Poll>,
    #[serde(rename = "p_mentions")]
    pub(crate) mentions: &'a [String],
    #[serde(rename = "p_album")]
    pub(crate) album: Option<&'a str>,
    #[serde(rename = "p_sticker")]
    pub(crate) sticker: Option<&'a str>,
    #[serde(rename = "p_silent")]
    pub(crate) silent: bool,
    #[serde(rename = "p_once")]
    pub(crate) once: bool,
}

/// Sends a message; the same `id` again returns the one already stored.
pub(crate) async fn send_message(token: &str, body: &NewMessage<'_>) -> Result<Row, ApiError> {
    http::post("/rest/v1/rpc/send_message", Some(token), body).await
}

/// Has the server let the user fetch a picture that is seen once, for a few
/// minutes.
pub(crate) async fn open_once(token: &str, id: &str) -> Result<(), ApiError> {
    call(token, "open_once", json!({ "p_id": id })).await
}

/// Has the server send a message at this time.
pub(crate) async fn schedule_message(
    token: &str,
    id: &str,
    conversation: &str,
    body: &str,
    at: &str,
    mentions: &[String],
    repeats: Option<&str>,
) -> Result<(), ApiError> {
    let body = json!({
        "p_id": id, "p_conversation_id": conversation, "p_body": body, "p_send_at": at, "p_mentions": mentions,
        "p_repeats": repeats,
    });
    call(token, "schedule_message", body).await
}

/// The user's messages waiting to be sent here, the next one first.
pub(crate) async fn my_scheduled(token: &str, conversation: &str) -> Result<Vec<Scheduled>, ApiError> {
    http::post("/rest/v1/rpc/my_scheduled", Some(token), &json!({ "p_conversation_id": conversation })).await
}

pub(crate) async fn cancel_scheduled(token: &str, id: &str) -> Result<(), ApiError> {
    call(token, "cancel_scheduled", json!({ "p_id": id })).await
}

/// Asks the server what a link leads to.
pub(crate) async fn link_preview(token: &str, link: &str) -> Result<Preview, ApiError> {
    http::post("/functions/v1/link-preview", Some(token), &json!({ "url": link })).await
}

/// Changes the words of an own message.
pub(crate) async fn edit_message(token: &str, id: &str, body: &str) -> Result<(), ApiError> {
    call(token, "edit_message", json!({ "p_id": id, "p_body": body })).await
}

/// Sets what the user chose in a poll; nothing takes the vote back.
pub(crate) async fn vote(token: &str, id: &str, choices: &[usize]) -> Result<(), ApiError> {
    call(token, "vote", json!({ "p_id": id, "p_choices": choices })).await
}

pub(crate) async fn close_poll(token: &str, id: &str) -> Result<(), ApiError> {
    call(token, "close_poll", json!({ "p_id": id })).await
}

/// Files the user sent whose messages are gone.
pub(crate) async fn lost_files(token: &str) -> Result<Vec<String>, ApiError> {
    #[derive(Deserialize)]
    struct Lost {
        path: String,
    }
    let lost: Vec<Lost> = http::post("/rest/v1/rpc/lost_files", Some(token), &json!({})).await?;
    Ok(lost.into_iter().map(|file| file.path).collect())
}

pub(crate) async fn recall_message(token: &str, id: &str) -> Result<(), ApiError> {
    call(token, "recall_message", json!({ "p_id": id })).await
}

/// Sets the user's reaction to a message; `None` takes it back.
pub(crate) async fn react(token: &str, id: &str, emoji: Option<&str>) -> Result<(), ApiError> {
    call(token, "react", json!({ "p_id": id, "p_emoji": emoji })).await
}

// --- Calls ------------------------------------------------------------------

pub(crate) async fn start_call(token: &str, id: &str, conversation: &str, video: bool) -> Result<(), ApiError> {
    call(token, "start_call", json!({ "p_id": id, "p_conversation_id": conversation, "p_video": video })).await
}

pub(crate) async fn answer_call(token: &str, id: &str) -> Result<(), ApiError> {
    call(token, "answer_call", json!({ "p_id": id })).await
}

/// Hangs up, declines or gives up; a call already over stays as it is.
pub(crate) async fn end_call(token: &str, id: &str) -> Result<(), ApiError> {
    call(token, "end_call", json!({ "p_id": id })).await
}

pub(crate) async fn send_call_signal(token: &str, id: &str, kind: &str, data: &str) -> Result<(), ApiError> {
    call(token, "send_call_signal", json!({ "p_id": id, "p_kind": kind, "p_data": data })).await
}

/// How a call is, with the other side's signals after number `after`. Asking
/// also keeps it alive.
pub(crate) async fn follow_call(token: &str, id: &str, after: i64) -> Result<CallState, ApiError> {
    http::post("/rest/v1/rpc/follow_call", Some(token), &json!({ "p_id": id, "p_after": after })).await
}

/// The servers that carry the media of a call where the devices cannot reach each
/// other, as a web page takes them: of the call between two with this id, or of
/// the group's in which the user has this seat. None if there are none.
pub(crate) async fn turn_servers(token: &str, call: Option<&str>, seat: Option<i64>) -> Result<Vec<Value>, ApiError> {
    #[derive(Deserialize)]
    struct Answer {
        servers: Vec<Value>,
    }
    let body = json!({ "call": call, "seat": seat });
    // Next to the database, which the function asks first: by itself it runs near
    // the user, and takes four times as long.
    let path = "/functions/v1/turn?forceFunctionRegion=eu-west-1";
    http::post(path, Some(token), &body).await.map(|answer: Answer| answer.servers)
}

/// The call ringing for the user, if there is one.
pub(crate) async fn incoming_call(token: &str) -> Result<Vec<Incoming>, ApiError> {
    http::post("/rest/v1/rpc/incoming_call", Some(token), &json!({})).await
}

/// Rings a group, or joins the call it has; the user's seat in it.
pub(crate) async fn start_group_call(
    token: &str,
    id: &str,
    conversation: &str,
    video: bool,
) -> Result<i64, ApiError> {
    let body = json!({ "p_id": id, "p_conversation_id": conversation, "p_video": video });
    http::post("/rest/v1/rpc/start_group_call", Some(token), &body).await
}

/// The user's seat in the call.
pub(crate) async fn join_group_call(token: &str, id: &str) -> Result<i64, ApiError> {
    http::post("/rest/v1/rpc/join_group_call", Some(token), &json!({ "p_id": id })).await
}

/// A seat already given up stays as it is.
pub(crate) async fn leave_group_call(token: &str, seat: i64) -> Result<(), ApiError> {
    call(token, "leave_group_call", json!({ "p_seat": seat })).await
}

pub(crate) async fn decline_group_call(token: &str, id: &str) -> Result<(), ApiError> {
    call(token, "decline_group_call", json!({ "p_id": id })).await
}

pub(crate) async fn send_group_signal(
    token: &str,
    seat: i64,
    to: i64,
    kind: &str,
    data: &str,
) -> Result<(), ApiError> {
    call(token, "send_group_signal", json!({ "p_seat": seat, "p_to": to, "p_kind": kind, "p_data": data })).await
}

/// How a group call is, with the signals after number `after`, or without
/// any. Asking also keeps the seat.
pub(crate) async fn follow_group_call(
    token: &str,
    seat: i64,
    after: Option<i64>,
) -> Result<GroupCallState, ApiError> {
    http::post("/rest/v1/rpc/follow_group_call", Some(token), &json!({ "p_seat": seat, "p_after": after })).await
}

/// The calls going on in the user's groups.
pub(crate) async fn my_group_calls(token: &str) -> Result<Vec<GroupCall>, ApiError> {
    http::post("/rest/v1/rpc/my_group_calls", Some(token), &json!({})).await
}
