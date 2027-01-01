//! Secret chats: between two friends, and unreadable for everybody else, also for
//! who runs the server. What seals them is in [`seal`].
//!
//! This device keeps the user's seeds (their recovery codes), and for each
//! secret chat the two public keys it began with. Those are taken from the server
//! once, when the chat is first seen; whatever it says of them later counts for
//! nothing, or it could put a key of its own in their place. That it did so from
//! the start is what the two find out by comparing the safety code.

pub(crate) mod seal;

use std::collections::{BTreeMap, HashMap};

use nsh_core::{prelude::*, storage::Storage};
use serde::{Deserialize, Serialize};

use crate::{
    chat::{self, cards},
    session,
    supabase::{
        ApiError,
        db::{self, Attachment, Conversation, Kind, Row},
        secret as server,
    },
};
use seal::{About, ChatKey, Public, Seed};

/// Not one of `chat:`, which a later version may drop to make room.
const KEY: &str = "secret";
/// In the place of a message this device cannot open.
pub(crate) const SHUT: &str = "🔒 Không đọc được tin này trên máy này";

/// A seed of the user. They have another once they lost the code of the first.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Own {
    code: String,
    public: String,
}

/// The keys of a secret chat.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Pair {
    /// Who it is with.
    peer: String,
    mine: String,
    theirs: String,
    /// The user compared the safety code.
    #[serde(default)]
    compared: bool,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
struct Kept {
    own: Vec<Own>,
    /// By conversation.
    chats: BTreeMap<String, Pair>,
}

#[derive(Clone, Default)]
struct State {
    kept: Kept,
    /// The public key the account has; `None` until the server said.
    account: Option<Option<String>>,
}

/// How the account and this device stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Standing {
    /// The user has not turned secret chats on.
    Off,
    /// This device can open them.
    Here,
    /// They were turned on elsewhere: this device needs the code.
    Elsewhere,
}

/// What a message of a secret chat says, as it is sealed.
#[derive(Serialize, Deserialize)]
struct Said {
    #[serde(default)]
    body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reply_to: Option<String>,
    /// With the key of its bytes, and what the server must not know of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    file: Option<Attachment>,
}

fn state() -> Signal<State> {
    global::<State>()
}

pub(crate) fn restore() {
    if let Some(kept) = Storage::get_item(KEY).and_then(|kept| serde_json::from_str(&kept).ok()) {
        state().set(State { kept, account: None });
    }
}

/// The user signed out: only their code opens the chats again.
pub(crate) fn reset() {
    Storage::remove_item(KEY);
    state().set(State::default());
}

/// Changes what is kept. Whether the device took it.
fn keep(change: impl FnOnce(&mut Kept)) -> bool {
    state().update(|state| change(&mut state.kept));
    let kept = state().with_untracked(|state| serde_json::to_string(&state.kept));
    let saved = kept.is_ok_and(|kept| Storage::set_item(KEY, kept).is_ok());
    if !saved {
        log::error!("the keys of the secret chats could not be saved");
    }
    saved
}

fn refused(code: &str) -> ApiError {
    ApiError::Refused { status: 400, code: code.to_owned() }
}

// --- Chats ------------------------------------------------------------------

/// Whether a conversation is secret (tracked). Once it was, it always is,
/// whatever the server says: nothing may be sent to it in the open.
pub(crate) fn is(conversation: &str) -> bool {
    state().with(|state| state.kept.chats.contains_key(conversation))
}

/// Whether this device has the user's key of a secret chat (tracked).
pub(crate) fn opens(conversation: &str) -> bool {
    state().with(|state| {
        state.kept.chats.get(conversation).is_some_and(|pair| state.kept.own.iter().any(|own| own.public == pair.mine))
    })
}

/// Whether some secret chat waits for a code (tracked).
pub(crate) fn any_shut() -> bool {
    let kept = state().with(|state| state.kept.clone());
    kept.chats.values().any(|pair| kept.own.iter().all(|own| own.public != pair.mine))
}

/// What the two compare (tracked); `None`: the chat has no whole pair of keys.
pub(crate) fn safety_code(conversation: &str) -> Option<String> {
    let pair = state().with(|state| state.kept.chats.get(conversation).cloned())?;
    Some(seal::safety_code(Public::read(&pair.mine)?, Public::read(&pair.theirs)?))
}

pub(crate) fn compared(conversation: &str) -> bool {
    state().with(|state| state.kept.chats.get(conversation).is_some_and(|pair| pair.compared))
}

pub(crate) fn set_compared(conversation: &str, compared: bool) {
    keep(|kept| {
        if let Some(pair) = kept.chats.get_mut(conversation) {
            pair.compared = compared;
        }
    });
}

/// Whether the other one had another key in another chat, and nobody compared
/// this one (tracked): they lost theirs, or somebody is between the two.
pub(crate) fn has_new_key(conversation: &str) -> bool {
    state().with(|state| {
        let chats = &state.kept.chats;
        chats.get(conversation).is_some_and(|pair| {
            !pair.compared && chats.values().any(|other| other.peer == pair.peer && other.theirs != pair.theirs)
        })
    })
}

/// Takes the keys of the secret chats seen for the first time, and opens the last
/// words of all of them.
pub(crate) fn learn(list: &mut [Conversation]) {
    let me = session::user_id();
    let new: Vec<(String, Pair)> = list
        .iter()
        .filter(|of| !untracked(|| is(&of.id)))
        .filter_map(|of| {
            let keys = of.secret_keys.as_ref()?;
            let other = keys.iter().find(|(user, _)| **user != me);
            let (peer, theirs) = other.map(|(user, key)| (user.clone(), key.clone())).unwrap_or_default();
            let mine = keys.get(&me).cloned().unwrap_or_default();
            Some((of.id.clone(), Pair { peer, mine, theirs, compared: false }))
        })
        .collect();
    if !new.is_empty() {
        keep(|kept| kept.chats.extend(new));
    }
    for of in list.iter_mut().filter(|of| untracked(|| is(&of.id))) {
        if of.last_event || of.last_deleted {
            continue;
        }
        let said = of.last_body.as_ref().map(|sealed| {
            let about = About {
                chat: &of.id,
                message: of.last_id.as_deref().unwrap_or_default(),
                sender: of.last_sender_id.as_deref().unwrap_or_default(),
            };
            key(&of.id).and_then(|key| open(&key, &about, sealed))
        });
        of.last_body = said.map(|said| match said {
            Some(said) => cards::in_line(&db::summary(&said.body, said.file.as_ref(), None)),
            None => tr!(SHUT).to_owned(),
        });
    }
}

/// The key of a secret chat; `None`: not on this device.
fn key(conversation: &str) -> Option<ChatKey> {
    let (code, theirs) = state().with_untracked(|state| {
        let pair = state.kept.chats.get(conversation)?;
        let own = state.kept.own.iter().find(|own| own.public == pair.mine)?;
        Some((own.code.clone(), pair.theirs.clone()))
    })?;
    ChatKey::new(&Seed::from_code(&code)?, Public::read(&theirs)?, conversation)
}

fn open(key: &ChatKey, about: &About, sealed: &str) -> Option<Said> {
    serde_json::from_str(&key.open(about, sealed)?).ok()
}

/// Opens those of `rows` that are from secret chats. What is not sealed there is
/// not from the other one: it is not shown as if it were.
pub(crate) fn open_rows(rows: &mut [Row]) {
    let mut keys: HashMap<String, Option<ChatKey>> = HashMap::new();
    for row in rows {
        let chat = &row.conversation_id;
        if untracked(|| is(chat)) {
            let key = keys.entry(chat.clone()).or_insert_with(|| key(chat));
            open_row(key.as_ref(), row);
        }
    }
}

fn open_row(key: Option<&ChatKey>, row: &mut Row) {
    row.attachment = None;
    row.reply_to = None;
    row.sticker = None;
    row.poll = None;
    row.once = false;
    row.forwarded = false;
    row.reactions.clear();
    row.mentions.clear();
    if row.deleted_at.is_some() {
        row.body.clear();
    }
    // A line about the chat is the server's.
    if row.deleted_at.is_some() || row.is_event {
        return;
    }
    let about = About { chat: &row.conversation_id, message: &row.id, sender: &row.sender_id };
    match key.and_then(|key| open(key, &about, &row.body)) {
        Some(said) => {
            row.attachment = said.file.map(|file| Attachment {
                path: format!("{}/{}", row.conversation_id, row.id),
                ..file
            });
            row.body = said.body;
            row.reply_to = said.reply_to;
        }
        None => tr!(SHUT).clone_into(&mut row.body),
    }
}

/// What a message says, as it goes to the server.
pub(crate) fn seal(
    conversation: &str,
    id: &str,
    body: &str,
    reply_to: Option<&str>,
    file: Option<&Attachment>,
) -> Result<String, ApiError> {
    let said = Said { body: body.to_owned(), reply_to: reply_to.map(str::to_owned), file: file.cloned() };
    let about = About { chat: conversation, message: id, sender: &session::user_id() };
    let sealed = serde_json::to_string(&said).ok().and_then(|said| key(conversation)?.seal(&about, &said));
    sealed.ok_or_else(|| refused("secret_shut"))
}

/// What the server is told of a file: that there is one.
pub(crate) fn cover(file: &Attachment) -> Attachment {
    #[allow(clippy::cast_precision_loss)]
    let size = file.size + seal::OVERHEAD as f64;
    Attachment {
        kind: Kind::File,
        path: file.path.clone(),
        name: "secret".to_owned(),
        size,
        mime: "application/octet-stream".to_owned(),
        width: None,
        height: None,
        duration: None,
        key: None,
    }
}

// --- The user's keys --------------------------------------------------------

/// How the account and this device stand (tracked); `None` until the server said.
pub(crate) fn standing() -> Option<Standing> {
    state().with(|state| {
        let account = state.account.as_ref()?;
        Some(match account {
            None => Standing::Off,
            Some(public) if state.kept.own.iter().any(|own| own.public == *public) => Standing::Here,
            Some(_) => Standing::Elsewhere,
        })
    })
}

/// The recovery code of the account (tracked), where this device has it.
pub(crate) fn code() -> Option<String> {
    state().with(|state| {
        let public = state.account.as_ref()?.as_ref()?;
        state.kept.own.iter().find(|own| own.public == *public).map(|own| own.code.clone())
    })
}

/// Whether signing out would leave something only the code opens (tracked).
pub(crate) fn has_keys() -> bool {
    state().with(|state| !state.kept.own.is_empty())
}

/// Asks the server which key the account has.
pub(crate) async fn refresh() -> Result<(), ApiError> {
    let account = server::my_key(&session::token().await?).await?;
    if session::signed_in() {
        state().update(|state| state.account = Some(account));
    }
    Ok(())
}

/// Gives the account a new key, in the place of the one it has. What the old one
/// opens stays shut without its code.
pub(crate) async fn turn_on() -> Result<(), ApiError> {
    let old = state().with_untracked(|state| state.account.clone()).flatten();
    let seed = Seed::new().ok_or_else(|| refused("secret_device"))?;
    let public = seed.public().text();
    let own = Own { code: seed.code(), public: public.clone() };
    // Here first: a key on the server that no device has opens nothing.
    if !keep(|kept| kept.own.push(own)) {
        return Err(refused("secret_device"));
    }
    let token = session::token().await?;
    match server::set_key(&token, &public, old.as_deref()).await {
        Ok(()) => {
            state().update(|state| state.account = Some(Some(public)));
            Ok(())
        }
        Err(error) => {
            // Without an answer the server may have taken it.
            if !error.is_temporary() {
                keep(|kept| kept.own.retain(|own| own.public != public));
            }
            let _ = refresh().await;
            Err(error)
        }
    }
}

/// Takes the code the user kept: of the account's key, or of an older one that
/// some chat began with.
pub(crate) async fn enter(code: &str) -> Result<(), ApiError> {
    let wrong = || refused("secret_code");
    let seed = Seed::from_code(code).ok_or_else(wrong)?;
    let public = seed.public().text();
    let fits = state().with_untracked(|state| {
        state.account.as_ref().is_some_and(|account| account.as_ref() == Some(&public))
            || state.kept.chats.values().any(|pair| pair.mine == public)
    });
    if !fits {
        return Err(wrong());
    }
    let known = state().with_untracked(|state| state.kept.own.iter().any(|own| own.public == public));
    if !known && !keep(|kept| kept.own.push(Own { code: seed.code(), public })) {
        return Err(refused("secret_device"));
    }
    chat::read_secret_again().await
}

/// The secret chat with a friend, made the first time; `None`: this device has
/// no key for it yet.
pub(crate) async fn with_friend(user: &str) -> Result<Option<String>, ApiError> {
    refresh().await?;
    if untracked(standing) != Some(Standing::Here) {
        return Ok(None);
    }
    let Some(public) = state().with_untracked(|state| state.account.clone()).flatten() else {
        return Ok(None);
    };
    let chat = server::start_chat(&session::token().await?, user, &public).await?;
    chat::refresh_conversations().await?;
    // Under this key, and with this friend: else what the server named is another
    // chat, maybe one it can read.
    let as_asked = state().with_untracked(|state| {
        state.kept.chats.get(&chat).is_some_and(|pair| pair.peer == user && pair.mine == public)
    });
    if as_asked { Ok(Some(chat)) } else { Err(refused("secret_other")) }
}
