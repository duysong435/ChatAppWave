//! The conversations and messages on this device, and what keeps them in
//! step with the server.

mod cache;
pub(crate) mod cards;
mod clear;
mod drafts;
mod expiry;
mod gallery;
mod later;
pub(crate) mod rows;
mod thread;
pub(crate) mod words;

use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    time::Duration,
};

use async_channel::Sender;
use nsh_core::{
    picker::{PickedFile, PickedStatus},
    platform::Lifecycle,
    prelude::*,
    time::unix_ms,
};

use cache::Unsent;
pub(crate) use clear::{answer_ask, ask_restore, clear, withdraw_ask};
pub(crate) use drafts::{draft, keep_draft};
pub(crate) use gallery::send_chosen;
pub(crate) use later::{cancel_scheduled, refresh_scheduled, schedule, scheduled};
pub(crate) use thread::{Album, Delivery, Message};
use thread::Thread;
use words::{EVERYONE, Piece};

use crate::{
    call, chat_head, hidden, labels,
    language,
    look::Look,
    media, nav,
    nearby::Place,
    people, preview, quiet, secret, session, snaps,
    supabase::{
        ApiError,
        db::{self, Attachment, Conversation, Kind, Member, NewMessage, Poll, Row, Sender as SenderName},
        realtime::{self, Event},
        storage::{self, Bucket},
    },
    stickers::{Sticker, own, shelf},
    sounds, stars, ui, wallpaper,
};

/// What a reply shows of the message it answers.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Quote {
    /// The message's number, once it is stored.
    pub(crate) seq: Option<i64>,
    pub(crate) sender_id: String,
    pub(crate) body: String,
    pub(crate) recalled: bool,
    /// When the message deletes itself.
    pub(crate) expires_at: Option<String>,
}

/// Between two attempts to send a message.
const RETRY: Duration = Duration::from_secs(5);
/// "Is typing" is told this often while the user writes, and shown a little
/// longer after the last time.
/// The letters a message holds, as the server has it.
pub(crate) const MAX_LENGTH: usize = 4000;
const TYPING_EVERY_MS: f64 = 4_000.0;
const TYPING_SHOWN: Duration = Duration::from_secs(6);

/// A message found by a search, for its room to show.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Jump {
    pub(crate) conversation: String,
    pub(crate) id: String,
    pub(crate) seq: i64,
}

#[derive(Clone, Default)]
struct Chats {
    /// `None` until first loaded.
    conversations: Option<Vec<Conversation>>,
    threads: HashMap<String, Thread>,
    members: HashMap<String, Vec<Member>>,
    /// Names by user id, also of people who left a group.
    names: HashMap<String, String>,
    /// Answered messages that are not loaded in their thread; `None`: gone.
    quotes: HashMap<String, Option<Quote>>,
    /// The pinned messages by conversation, the last one pinned first, and
    /// which one was on top when they were fetched.
    pins: HashMap<String, (String, Vec<String>)>,
    online: bool,
    /// Who is writing: conversation, user, and the last time it was told.
    typing: Vec<(String, String, u64)>,
    typed: u64,
    /// When the user's own writing was told last, and where.
    told_typing: Option<(String, f64)>,
    jump: Option<Jump>,
    /// Messages to send, in order. One worker takes them, so that leaving
    /// the page does not stop a message halfway.
    outbox: Option<Sender<(String, String)>>,
    /// Conversations whose deleted messages are back, to be fetched.
    back: Option<Sender<String>>,
}

fn chats() -> Signal<Chats> {
    global::<Chats>()
}

pub(crate) fn reset() {
    chats().set(Chats::default());
    drafts::reset();
    later::reset();
    preview::reset();
    wallpaper::reset();
    sounds::reset();
    cache::clear();
    media::clear();
    own::reset();
    shelf::reset();
    if !chat_head::here() {
        chat_head::reset();
    }
}

// --- Reading ----------------------------------------------------------------

pub(crate) fn loaded() -> bool {
    chats().with(|chats| chats.conversations.is_some())
}

pub(crate) fn online() -> bool {
    chats().with(|chats| chats.online)
}

pub(crate) fn conversation_count() -> usize {
    chats().with(|chats| chats.conversations.as_ref().map_or(0, Vec::len))
}

pub(crate) fn conversation_at(index: usize) -> Option<Conversation> {
    chats().with(|chats| chats.conversations.as_ref()?.get(index).cloned())
}

/// One conversation (tracked where it is read).
pub(crate) fn conversation(id: &str) -> Option<Conversation> {
    chats().with(|chats| chats.conversations.iter().flatten().find(|c| c.id == id).cloned())
}

/// The chat of two with this person, if there is one; not a secret one.
pub(crate) fn with_person(user: &str) -> Option<String> {
    let theirs = |c: &&Conversation| !c.is_group && c.peer_id.as_deref() == Some(user) && c.secret_keys.is_none();
    chats().with(|chats| chats.conversations.iter().flatten().find(theirs).map(|c| c.id.clone()))
}

/// "Lan đang nhập…"; empty when nobody is.
pub(crate) fn typing(conversation: &str) -> String {
    let writing: Vec<String> = chats().with(|chats| {
        chats.typing.iter().filter(|(c, ..)| c == conversation).map(|(_, user, _)| user.clone()).collect()
    });
    let names: Vec<String> =
        writing.iter().map(|user| who(conversation, user)).filter(|name| !name.is_empty()).collect();
    match names.as_slice() {
        [] => String::new(),
        [one] => tr!("{one} đang nhập…", one),
        [one, two] => tr!("{one} và {two} đang nhập…", one, two),
        _ => tr!("{0} người đang nhập…", names.len()),
    }
}

/// The message a search asks the room of `conversation` to show.
pub(crate) fn jump(conversation: &str) -> Option<Jump> {
    chats().with(|chats| chats.jump.clone().filter(|jump| jump.conversation == conversation))
}

pub(crate) fn members(conversation: &str) -> Vec<Member> {
    chats().with(|chats| chats.members.get(conversation).cloned().unwrap_or_default())
}

/// How long an ordinary member of this group waits between two messages, in
/// seconds; 0: not at all (tracked).
pub(crate) fn slow_seconds(conversation: &str) -> u32 {
    chats().with(|chats| chats.members.get(conversation)?.first().map(|one| one.group.slow_seconds)).unwrap_or(0)
}

/// Whether slow mode makes the user wait after each message (tracked).
pub(crate) fn is_slowed(conversation: &str) -> bool {
    let me = session::user_id();
    chats().with(|chats| {
        let mine = chats.members.get(conversation).and_then(|all| all.iter().find(|one| one.profile.id == me));
        mine.is_some_and(|mine| mine.group.slow_seconds > 0 && !mine.is_owner && !mine.is_admin)
    })
}

/// How many seconds the user still waits before the next message (tracked).
pub(crate) fn slow_wait(conversation: &str, now: f64) -> u32 {
    let me = session::user_id();
    let left = chats().with(|chats| {
        let mine = chats.members.get(conversation)?.iter().find(|one| one.profile.id == me)?;
        let slow = f64::from(mine.group.slow_seconds) * 1000.0;
        if mine.is_owner || mine.is_admin || slow == 0.0 {
            return None;
        }
        let messages = &chats.threads.get(conversation)?.messages;
        let counts = |m: &&Message| m.sender_id == me && !m.is_event && m.delivery != Delivery::Failed;
        let last = messages.iter().rev().find(counts)?;
        let at = chrono::DateTime::parse_from_rfc3339(&last.created_at).ok()?.timestamp_millis();
        // The clock of the device may be wrong: never longer than the rule.
        #[allow(clippy::cast_precision_loss)]
        Some((at as f64 + slow - now).clamp(0.0, slow))
    });
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    left.map_or(0, |left| (left / 1000.0).ceil() as u32)
}

/// What the group says of one of its people (tracked).
pub(crate) fn tag_of(conversation: &str, user_id: &str) -> Option<String> {
    chats().with(|chats| chats.members.get(conversation)?.iter().find(|one| one.profile.id == user_id)?.tag.clone())
}

pub(crate) fn name_of(user_id: &str) -> String {
    people::nickname(user_id).unwrap_or_else(|| own_name(user_id))
}

/// How somebody calls themselves.
fn own_name(user_id: &str) -> String {
    chats().with(|chats| chats.names.get(user_id).cloned().unwrap_or_default())
}

/// The newest stored message's number, once it is known to be the newest.
pub(crate) fn newest(conversation: &str) -> Option<i64> {
    chats().with(|chats| chats.threads.get(conversation).filter(|t| t.cursor.is_some())?.newest())
}

/// Whether the other person of a chat of two has read the message at
/// `index`, said only under the user's last one.
pub(crate) fn read_by_peer(conversation: &str, index: usize) -> bool {
    let me = session::user_id();
    chats().with(|chats| {
        let read = chats.conversations.iter().flatten()
            .find(|c| c.id == conversation)
            .and_then(|c| c.peer_read_seq);
        let (Some(read), Some(thread)) = (read, chats.threads.get(conversation)) else {
            return false;
        };
        let own = thread.messages.get(index).filter(|m| m.sender_id == me);
        own.and_then(|m| m.seq).is_some_and(|seq| seq <= read)
    })
}

/// The last message, if it is being sent for the first time.
pub(crate) fn sending(conversation: &str) -> Option<String> {
    chats().with(|chats| {
        let last = chats.threads.get(conversation)?.messages.last()?;
        (last.delivery == Delivery::Sending).then(|| last.id.clone())
    })
}

pub(crate) fn message_count(conversation: &str) -> usize {
    chats().with(|chats| chats.threads.get(conversation).map_or(0, |t| t.messages.len()))
}

pub(crate) fn message_ids(conversation: &str) -> Vec<String> {
    chats().with(|chats| {
        chats.threads.get(conversation).into_iter()
            .flat_map(|t| t.messages.iter().map(|m| m.id.clone()))
            .collect()
    })
}

pub(crate) fn message_at(conversation: &str, index: usize) -> Option<Message> {
    chats().with(|chats| chats.threads.get(conversation)?.messages.get(index).cloned())
}

/// How the message at this place shows with the pictures sent with it.
pub(crate) fn album_at(conversation: &str, index: usize) -> Album {
    chats().with(|chats| chats.threads.get(conversation).map_or(Album::No, |thread| thread.album(index)))
}

pub(crate) fn message(conversation: &str, id: &str) -> Option<Message> {
    chats().with(|chats| chats.threads.get(conversation)?.messages.iter().find(|m| m.id == id).cloned())
}

/// A message in one line.
pub(crate) fn summary(message: &Message) -> String {
    cards::in_line(&db::summary(&message.body, message.attachment.as_ref(), message.poll))
}

pub(crate) fn reaction_of(conversation: &str, id: &str, user_id: &str) -> Option<String> {
    chats().with(|chats| {
        let message = chats.threads.get(conversation)?.messages.iter().find(|m| m.id == id)?;
        message.reactions.get(user_id).cloned()
    })
}

/// The time of the message at `index` if it is the first of its day.
pub(crate) fn starts_day(conversation: &str, index: usize) -> Option<String> {
    chats().with(|chats| {
        let messages = &chats.threads.get(conversation)?.messages;
        let day = ui::day(&messages.get(index)?.created_at)?;
        let before = index.checked_sub(1).and_then(|i| ui::day(&messages[i].created_at));
        (before.as_ref() != Some(&day)).then_some(day)
    })
}

/// The message a reply answers; `None` when it is gone or not loaded.
pub(crate) fn quote(conversation: &str, id: &str) -> Option<Quote> {
    chats().with(|chats| {
        let loaded = chats.threads.get(conversation).and_then(|t| t.messages.iter().find(|m| m.id == id));
        match loaded {
            Some(m) => Some(Quote {
                seq: m.seq,
                sender_id: m.sender_id.clone(),
                body: summary(m),
                recalled: m.recalled,
                expires_at: m.expires_at.clone(),
            }),
            None => chats.quotes.get(id).cloned().flatten(),
        }
    })
}

/// The names a message's text may hold after an "@".
pub(crate) fn names_in(message: &Message) -> Vec<String> {
    if message.mentions.is_empty() {
        return Vec::new();
    }
    message.mentions.iter().map(|user| own_name(user)).chain(EVERYONE.map(str::to_owned)).collect()
}

/// Who can be named in a group, by id and own name: all but the user.
pub(crate) fn nameable(conversation: &str) -> Vec<(String, String)> {
    let me = session::user_id();
    let people = members(conversation).into_iter().map(|member| (member.profile.id, member.profile.display_name));
    people.filter(|(user, _)| *user != me).collect()
}

/// The people of a group whom `body` names.
fn mentioned_in(conversation: &str, body: &str) -> Vec<String> {
    if !body.contains('@') || !untracked(|| self::conversation(conversation)).is_some_and(|c| c.is_group) {
        return Vec::new();
    }
    let people = untracked(|| nameable(conversation));
    let names: Vec<String> = people.iter().map(|(_, name)| name.clone()).chain(EVERYONE.map(str::to_owned)).collect();
    let named: Vec<String> = words::pieces(body, &names)
        .into_iter()
        .filter_map(|piece| match piece {
            Piece::Name(name) => Some(name[1..].to_owned()),
            _ => None,
        })
        .collect();
    let everyone = named.iter().any(|name| EVERYONE.contains(&name.as_str()));
    people.into_iter().filter(|(_, name)| everyone || named.contains(name)).map(|(user, _)| user).collect()
}

/// How a conversation calls one of its people.
pub(crate) fn who(conversation: &str, user_id: &str) -> String {
    if user_id == session::user_id() {
        return tr!("Bạn").to_owned();
    }
    match name_of(user_id) {
        name if !name.is_empty() => name,
        _ => self::conversation(conversation).filter(|c| !c.is_group).map(|c| c.title).unwrap_or_default(),
    }
}

// --- Changing ---------------------------------------------------------------

pub(crate) async fn refresh_conversations() -> Result<(), ApiError> {
    let token = session::token().await?;
    let mut list = db::conversations(&token).await?;
    list.iter_mut().for_each(|c| language::title(&mut c.title));
    if session::signed_in() {
        secret::learn(&mut list);
        people::learn_pictures(list.iter().filter_map(|c| Some((c.peer_id.clone()?, c.peer_avatar.clone()))));
        chat_head::learn(&list);
        let ids: Vec<String> = list.iter().map(|c| c.id.clone()).collect();
        batch(|| {
            let before = chats().with_untracked(|chats| clear::of(chats.conversations.as_deref().unwrap_or_default()));
            let now = clear::of(&list);
            // Out of a group: nothing of it stays, nor its pages.
            chats().update(|chats| {
                chats.conversations = Some(list);
                chats.threads.retain(|id, _| ids.contains(id));
                chats.members.retain(|id, _| ids.contains(id));
            });
            clear::follow(&before, &now);
            nav::keep_conversations(&ids);
            wallpaper::keep_conversations(&ids);
            sounds::keep_conversations(&ids);
        });
        save_list();
        save_unsent();
    }
    Ok(())
}

pub(crate) async fn refresh_members(conversation: &str) -> Result<(), ApiError> {
    let list = db::members(&session::token().await?, conversation).await?;
    people::learn_pictures(list.iter().map(|m| (m.profile.id.clone(), m.profile.avatar_path.clone())));
    chats().update(|chats| {
        for member in &list {
            chats.names.insert(member.profile.id.clone(), member.profile.display_name.clone());
        }
        chats.members.insert(conversation.to_owned(), list);
    });
    Ok(())
}

/// Tells the server the user has seen everything up to `seq`.
pub(crate) async fn mark_read(conversation: &str, seq: i64) -> Result<(), ApiError> {
    if untracked(|| labels::unread(conversation)) {
        labels::mark_unread(conversation, false).await?;
    }
    let unread = chats().with_untracked(|chats| {
        chats.conversations.iter().flatten().any(|c| c.id == conversation && c.unread > 0)
    });
    if !unread {
        return Ok(());
    }
    db::mark_read(&session::token().await?, conversation, seq).await?;
    chats().update(|chats| {
        if let Some(c) = chats.conversations.iter_mut().flatten().find(|c| c.id == conversation) {
            c.unread = 0;
            c.mentioned = false;
        }
    });
    Ok(())
}

/// Takes back an own message for everybody.
pub(crate) async fn recall(conversation: &str, id: &str) -> Result<(), ApiError> {
    let token = session::token().await?;
    db::recall_message(&token, id).await?;
    // Nobody can read the file any more; the server need not keep it.
    let file = with_thread(conversation, |thread| {
        thread.messages.iter().find(|m| m.id == id).and_then(|m| m.attachment.clone())
    });
    if let Some(file) = file
        && let Err(error) = storage::delete(&token, Bucket::Media, &[file.path]).await
    {
        log::warn!("the file of a message taken back stays: {error:?}");
    }
    let rows = rows::changed(&token, conversation).await?;
    learn_names(&rows);
    take_changes(conversation, rows);
    save_thread(conversation);
    refresh_conversations().await
}

/// Takes over changed messages; the files of those taken back go.
fn take_changes(conversation: &str, rows: Vec<Row>) {
    for row in rows.iter().filter(|row| row.deleted_at.is_some()) {
        media::forget(&row.id);
    }
    with_thread(conversation, |thread| thread.update(rows));
}

/// Reacts to a message; the reaction it has already is taken back.
pub(crate) async fn react(conversation: &str, id: &str, emoji: &str) -> Result<(), ApiError> {
    let me = session::user_id();
    let has = chats().with_untracked(|chats| {
        let message = chats.threads.get(conversation)?.messages.iter().find(|m| m.id == id)?;
        message.reactions.get(&me).cloned()
    });
    let emoji = (has.as_deref() != Some(emoji)).then_some(emoji);
    db::react(&session::token().await?, id, emoji).await?;
    with_thread(conversation, |thread| {
        if let Some(message) = thread.messages.iter_mut().find(|m| m.id == id) {
            match emoji {
                Some(emoji) => message.reactions.insert(me, emoji.to_owned()),
                None => message.reactions.remove(&me),
            };
        }
    });
    save_thread(conversation);
    Ok(())
}

/// Changes the words of an own message for everybody.
pub(crate) async fn edit(conversation: &str, id: &str, body: &str) -> Result<(), ApiError> {
    let body = body.trim();
    let token = session::token().await?;
    if untracked(|| secret::is(conversation)) {
        let reply_to = with_thread(conversation, |thread| {
            thread.messages.iter().find(|m| m.id == id).and_then(|m| m.reply_to.clone())
        });
        let sealed = secret::seal(conversation, id, body, reply_to.as_deref(), None)?;
        db::edit_message(&token, id, &sealed).await?;
    } else {
        db::edit_message(&token, id, body).await?;
    }
    with_thread(conversation, |thread| {
        if let Some(message) = thread.messages.iter_mut().find(|m| m.id == id) {
            message.body = body.to_owned().into();
            message.edited = true;
        }
    });
    save_thread(conversation);
    refresh_conversations().await
}

/// Chooses an option of a poll, or takes the choice back.
pub(crate) async fn vote(conversation: &str, id: &str, option: usize) -> Result<(), ApiError> {
    let me = session::user_id();
    let voted = with_thread(conversation, |thread| {
        let message = thread.messages.iter().find(|m| m.id == id)?;
        let poll = message.poll?;
        Some((chosen(message.chosen(), option, poll.multiple), poll.hidden || poll.quiz))
    });
    let Some((choices, only_server_knows)) = voted else {
        return Ok(());
    };
    db::vote(&session::token().await?, id, &choices).await?;
    if only_server_knows {
        // The vote counts: what came of it can also come with the next sync.
        let read = async { rows::by_id(&session::token().await?, &[id.to_owned()]).await };
        if let Ok(rows) = read.await {
            with_thread(conversation, |thread| thread.update(rows));
            save_thread(conversation);
        }
        return Ok(());
    }
    with_thread(conversation, |thread| {
        if let Some(message) = thread.messages.iter_mut().find(|m| m.id == id) {
            if choices.is_empty() {
                message.votes.remove(&me);
            } else {
                message.votes.insert(me, choices);
            }
        }
    });
    save_thread(conversation);
    Ok(())
}

/// The choices after `option` was pressed.
fn chosen(before: &[usize], option: usize, multiple: bool) -> Vec<usize> {
    let mut after: Vec<usize> = before.iter().copied().filter(|o| *o != option && multiple).collect();
    if !before.contains(&option) {
        after.push(option);
        after.sort_unstable();
    }
    after
}

/// Ends an own poll.
pub(crate) async fn close_poll(conversation: &str, id: &str) -> Result<(), ApiError> {
    db::close_poll(&session::token().await?, id).await?;
    with_thread(conversation, |thread| {
        if let Some(poll) = thread.messages.iter_mut().find(|m| m.id == id).and_then(|m| m.poll.as_mut()) {
            poll.closed = true;
        }
    });
    save_thread(conversation);
    Ok(())
}

/// Keeps a conversation on top of the list, puts it away, or neither.
pub(crate) async fn mark(conversation: &str, pinned: bool, archived: bool) -> Result<(), ApiError> {
    db::mark_conversation(&session::token().await?, conversation, pinned, archived).await?;
    refresh_conversations().await
}

pub(crate) fn look(conversation: &str) -> Look {
    self::conversation(conversation).map_or(Look::of(None), |of| Look::of(of.theme.as_deref()))
}

/// Changes the colors of a conversation for everyone in it.
pub(crate) async fn set_look(conversation: &str, look: Look) -> Result<(), ApiError> {
    db::set_theme(&session::token().await?, conversation, look.key()).await?;
    refresh_conversations().await
}

/// New messages delete themselves after these seconds; `None`: they stay.
pub(crate) async fn set_timer(conversation: &str, seconds: Option<u32>) -> Result<(), ApiError> {
    db::set_timer(&session::token().await?, conversation, seconds).await?;
    refresh_conversations().await
}

/// The conversation of the user with themselves, made the first time.
pub(crate) async fn open_saved() -> Result<String, ApiError> {
    let known = chats().with_untracked(|chats| {
        chats.conversations.iter().flatten().find(|c| c.is_saved).map(|c| c.id.clone())
    });
    if let Some(id) = known {
        return Ok(id);
    }
    let id = db::open_saved(&session::token().await?).await?;
    refresh_conversations().await?;
    Ok(id)
}

/// The user is writing here: tells the others, now and then.
pub(crate) fn write(conversation: &str) {
    if untracked(|| self::conversation(conversation)).is_some_and(|c| c.is_saved) {
        return;
    }
    let now = unix_ms();
    let told = chats().with_untracked(|chats| {
        chats.told_typing.as_ref().is_some_and(|(c, at)| c == conversation && now - at < TYPING_EVERY_MS)
    });
    if told {
        return;
    }
    let conversation = conversation.to_owned();
    chats().update(|chats| chats.told_typing = Some((conversation.clone(), now)));
    spawn(async move {
        if let Ok(token) = session::token().await {
            let _ = db::typing(&token, &conversation).await;
        }
    });
}

/// When the conversations muted for a while are not any more.
pub(crate) fn mutes_end() -> Vec<String> {
    chats().with(|chats| {
        chats.conversations.iter().flatten().filter_map(|c| c.muted_until.clone()).collect()
    })
}

/// Keeps a message on top of its conversation, or no longer.
pub(crate) async fn pin(conversation: &str, id: &str, pinned: bool) -> Result<(), ApiError> {
    db::pin_message(&session::token().await?, id, pinned).await?;
    refresh_conversations().await?;
    load_pins(conversation).await
}

/// The messages pinned in a conversation; the one on top alone until all are
/// fetched.
pub(crate) fn pins(conversation: &str) -> Vec<String> {
    let Some(top) = self::conversation(conversation).and_then(|c| c.pinned_id) else {
        return Vec::new();
    };
    chats().with(|chats| match chats.pins.get(conversation) {
        Some((of, ids)) if *of == top => ids.clone(),
        _ => vec![top],
    })
}

pub(crate) async fn load_pins(conversation: &str) -> Result<(), ApiError> {
    let Some(top) = untracked(|| self::conversation(conversation)).and_then(|c| c.pinned_id) else {
        return Ok(());
    };
    let found = db::pinned(&session::token().await?, conversation).await?;
    let ids = found.into_iter().map(|hit| hit.id).collect();
    chats().update(|chats| drop(chats.pins.insert(conversation.to_owned(), (top, ids))));
    load_quotes(conversation).await
}

/// Asks a message's room to show it.
pub(crate) fn show(jump: Option<Jump>) {
    chats().update(|chats| chats.jump = jump);
}

/// Loads a conversation back to message `seq` and a little before.
pub(crate) async fn load_back_to(conversation: &str, seq: i64) -> Result<(), ApiError> {
    let from = (seq - i64::try_from(db::PAGE).unwrap_or(0) / 2).max(0);
    while let Some(oldest) = with_thread(conversation, |t| t.oldest()).filter(|oldest| *oldest > seq) {
        let token = session::token().await?;
        let rows = rows::between(&token, conversation, from, oldest).await?;
        if rows.is_empty() {
            break;
        }
        learn_names(&rows);
        with_thread(conversation, |thread| {
            // Whether there are more is known when they are asked for.
            thread.has_older = true;
            thread.merge(rows);
        });
    }
    load_quotes(conversation).await
}

/// Loads the secret chats anew: this device can open them now.
pub(crate) async fn read_secret_again() -> Result<(), ApiError> {
    let open: Vec<String> = chats().with_untracked(|chats| chats.threads.keys().cloned().collect());
    for conversation in cache::threads().into_iter().filter(|id| untracked(|| secret::is(id))) {
        cache::save_thread(&conversation, &[]);
    }
    chats().update(|chats| {
        chats.quotes.clear();
        for (_, thread) in chats.threads.iter_mut().filter(|(id, _)| untracked(|| secret::is(id))) {
            thread.forget();
        }
    });
    refresh_conversations().await?;
    for conversation in open {
        // The quotes of all of them went.
        if untracked(|| secret::is(&conversation)) {
            sync_thread(&conversation).await?;
        } else {
            load_quotes(&conversation).await?;
        }
    }
    Ok(())
}

/// Loads what is missing at the end of a conversation: its newest page the
/// first time, everything since the last sync later.
pub(crate) async fn sync_thread(conversation: &str) -> Result<(), ApiError> {
    // Made first, so that a message arriving during the load is kept.
    open_thread(conversation);
    loop {
        let token = session::token().await?;
        let cursor = with_thread(conversation, |thread| thread.cursor);
        let rows = match cursor {
            None => rows::before(&token, conversation, None).await?,
            Some(cursor) => {
                rows::after(&token, conversation, thread::resume_after(cursor)).await?
            }
        };
        let full = rows.len() == db::PAGE;
        learn_names(&rows);
        let advanced = with_thread(conversation, |thread| {
            if cursor.is_none() {
                thread.has_older = full;
            }
            thread.synced(rows)
        });
        if cursor.is_none() || !full || !advanced {
            break;
        }
    }
    save_thread(conversation);
    load_quotes(conversation).await
}

pub(crate) async fn load_older(conversation: &str) -> Result<(), ApiError> {
    let Some(oldest) = with_thread(conversation, |t| t.has_older.then(|| t.oldest()).flatten())
    else {
        return Ok(());
    };
    let token = session::token().await?;
    let rows = rows::before(&token, conversation, Some(oldest)).await?;
    learn_names(&rows);
    with_thread(conversation, |thread| {
        thread.has_older = rows.len() == db::PAGE;
        thread.merge(rows);
    });
    load_quotes(conversation).await
}

/// Fetches the answered messages, and the pinned ones, that are not in the
/// thread.
pub(crate) async fn load_quotes(conversation: &str) -> Result<(), ApiError> {
    let missing: Vec<String> = chats().with_untracked(|chats| {
        let Some(thread) = chats.threads.get(conversation) else {
            return Vec::new();
        };
        let pinned = chats.conversations.iter().flatten()
            .find(|c| c.id == conversation)
            .and_then(|c| c.pinned_id.clone());
        let pinned = pinned.into_iter().chain(chats.pins.get(conversation).map(|(_, ids)| ids.clone()).unwrap_or_default());
        let mut ids: Vec<String> = thread.messages.iter().filter_map(|m| m.reply_to.clone()).chain(pinned)
            .filter(|id| !chats.quotes.contains_key(id) && !thread.messages.iter().any(|m| m.id == *id))
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    });
    // An id is 36 characters: addresses stay short enough.
    for ids in missing.chunks(db::PAGE) {
        let rows = rows::by_id(&session::token().await?, ids).await?;
        learn_names(&rows);
        chats().update(|chats| {
            for id in ids {
                chats.quotes.insert(id.clone(), None);
            }
            for row in rows {
                chats.quotes.insert(row.id.clone(), Some(quote_of(row)));
            }
        });
    }
    Ok(())
}

fn quote_of(row: Row) -> Quote {
    Quote {
        seq: Some(row.seq),
        body: cards::in_line(&db::summary(&row.body, row.attachment.as_ref(), row.poll)),
        sender_id: row.sender_id,
        recalled: row.deleted_at.is_some(),
        expires_at: row.expires_at,
    }
}

/// Shows a message at once and queues it to be sent.
pub(crate) fn send(conversation: &str, body: &str, reply_to: Option<String>) {
    send_text(conversation, body, reply_to, false);
}

/// Sends a message; `silent`: it notifies nobody.
pub(crate) fn send_text(conversation: &str, body: &str, reply_to: Option<String>, silent: bool) {
    let body = body.trim();
    if body.is_empty() {
        return;
    }
    let mentions = mentioned_in(conversation, body);
    post(conversation, Message { mentions, silent, ..Message::draft(session::user_id(), body, reply_to) });
}

pub(crate) fn send_place(conversation: &str, place: Place) {
    post(conversation, Message::draft(session::user_id(), &cards::place(place), None));
}

/// Sends who somebody is, for others to find them by.
pub(crate) fn send_person(conversation: &str, name: &str, username: &str) {
    post(conversation, Message::draft(session::user_id(), &cards::person(name, username), None));
}

pub(crate) fn send_sticker(conversation: &str, sticker: &Sticker, reply_to: Option<String>) {
    let draft = Message::draft(session::user_id(), &sticker.words, reply_to);
    post(conversation, Message { sticker: Some(sticker.id.clone()), ..draft });
}

/// Sends one of the user's own stickers: a copy, which stays when they remove it.
pub(crate) fn send_own_sticker(conversation: &str, id: &str, reply_to: Option<String>) {
    let draft = Message::draft(session::user_id(), "", reply_to);
    let kept = own::picture(id);
    media::duplicate(id, &draft.id);
    let size = media::size(&draft.id);
    #[allow(clippy::cast_precision_loss)]
    let attachment = Attachment { path: format!("{conversation}/{}", draft.id), size: size as f64, ..kept.clone() };
    post(conversation, Message { attachment: Some(attachment), copy_of: Some(kept.path), ..draft });
}

/// Asks the people of a conversation: a question, and two options at least.
pub(crate) fn send_poll(conversation: &str, question: &str, options: &[String], poll: Poll) {
    let line = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let lines: Vec<String> =
        std::iter::once(question).chain(options.iter().map(String::as_str)).map(line).collect();
    let draft = Message::draft(session::user_id(), &lines.join("\n"), None);
    post(conversation, Message { poll: Some(poll), ..draft });
}

/// Sends a stored message on to other conversations. Not into a secret one, nor
/// its file out of one: the server copies files, which it cannot open.
pub(crate) fn forward(message: &Message, conversations: &[String]) {
    if message.attachment.as_ref().is_some_and(|file| file.key.is_some()) {
        return;
    }
    for conversation in conversations.iter().filter(|conversation| !untracked(|| secret::is(conversation))) {
        open_thread(conversation);
        let mut copy = Message::draft(session::user_id(), &message.body, None);
        copy.forwarded = true;
        copy.sticker.clone_from(&message.sticker);
        // Asked anew: with no end, and a quiz only by who knows its answer.
        copy.poll = message.poll.map(|poll| Poll {
            closed: false,
            until: None,
            quiz: poll.quiz && poll.answer.is_some(),
            ..poll
        });
        if let Some(file) = &message.attachment {
            media::duplicate(&message.id, &copy.id);
            copy.copy_of = Some(file.path.clone());
            copy.attachment = Some(Attachment { path: format!("{conversation}/{}", copy.id), ..file.clone() });
        }
        post(conversation, copy);
    }
}

/// Sends what another app shared: each file, then the words.
pub(crate) fn send_shared(conversations: &[String], text: &str, files: &[(PickedFile, Kind)]) {
    for conversation in conversations {
        open_thread(conversation);
        for kind in [Kind::Image, Kind::File] {
            let files = files.iter().filter(|(_, of)| *of == kind).map(|(file, _)| file.clone());
            send_files(conversation, files.collect(), kind, None, false);
        }
        // As much in each as a message holds.
        let letters: Vec<char> = text.chars().collect();
        for part in letters.chunks(MAX_LENGTH) {
            send(conversation, &part.iter().collect::<String>(), None);
        }
    }
}

fn post(conversation: &str, message: Message) {
    let id = message.id.clone();
    with_thread(conversation, |thread| thread.messages.push(message));
    save_unsent();
    enqueue(conversation, id);
}

/// Sends files the user picked, each a message, pictures as an album; the
/// first answers `reply_to`. Whether all could be taken.
pub(crate) fn send_files(
    conversation: &str,
    files: Vec<PickedFile>,
    kind: Kind,
    mut reply_to: Option<String>,
    once: bool,
) -> bool {
    let mut all = true;
    let album = (kind == Kind::Image && files.len() > 1).then(|| uuid::Uuid::new_v4().to_string());
    for file in files {
        let bytes = file.data.bytes();
        let draft = Message::draft(session::user_id(), "", None);
        if file.status != PickedStatus::Read || bytes.is_empty() || !media::keep(&draft.id, bytes) {
            all = false;
            continue;
        }
        let mime = media::video_type(&file.name).filter(|_| kind == Kind::File).unwrap_or(&file.mime);
        let mut attachment =
            media::describe(conversation, &draft.id, kind, &file.name, mime, bytes.len() as u64);
        if kind == Kind::Image {
            attachment.width = Some(f64::from(file.size.width.0));
            attachment.height = Some(f64::from(file.size.height.0));
        }
        let (attachment, reply_to, album) = (Some(attachment), reply_to.take(), album.clone());
        post(conversation, Message { attachment, reply_to, album, once, ..draft });
    }
    all
}

/// Lets the user see a picture that is seen once: from now on it was.
pub(crate) async fn open_once(conversation: &str, id: &str) -> Result<(), ApiError> {
    db::open_once(&session::token().await?, id).await?;
    with_thread(conversation, |thread| {
        if let Some(message) = thread.messages.iter_mut().find(|m| m.id == id) {
            message.opened = true;
        }
    });
    save_thread(conversation);
    Ok(())
}

/// Sends the recording kept under `id`. Whether there was one.
pub(crate) fn send_voice(conversation: &str, id: &str, seconds: f64, reply_to: Option<String>) -> bool {
    let size = media::size(id);
    if size == 0 {
        return false;
    }
    let mut attachment = media::describe(conversation, id, Kind::Voice, "tin-thoai.m4a", "audio/mp4", size);
    attachment.duration = Some(seconds);
    let draft = Message::draft(session::user_id(), "", reply_to);
    post(conversation, Message { id: id.to_owned(), attachment: Some(attachment), ..draft });
    true
}

/// How wide a round video is recorded, in pixels.
const ROUND_SIDE: f64 = 384.0;

/// Sends the round video just recorded under `id`. Whether there is one.
pub(crate) fn send_round(conversation: &str, id: &str, mime: &str, seconds: f64, reply_to: Option<String>) -> bool {
    media::mend(id);
    let size = media::size(id);
    if size == 0 {
        return false;
    }
    let name = format!("{}{}", crate::supabase::db::ROUND, if mime == "video/mp4" { "mp4" } else { "webm" });
    let attachment = Attachment {
        width: Some(ROUND_SIDE),
        height: Some(ROUND_SIDE),
        duration: Some(seconds),
        ..media::describe(conversation, id, Kind::File, &name, mime, size)
    };
    let draft = Message::draft(session::user_id(), "", reply_to);
    post(conversation, Message { id: id.to_owned(), attachment: Some(attachment), ..draft });
    true
}

/// Answers a snap: its picture, then `words` that answer it, as what a message
/// with a file says is shown nowhere. `about` says which one it is instead, when
/// its picture is not here.
pub(crate) fn answer_snap(conversation: &str, snap: &Attachment, about: &str, words: &str) {
    open_thread(conversation);
    let draft = Message::draft(session::user_id(), "", None);
    media::duplicate(snap.message_id(), &draft.id);
    let size = media::size(&draft.id);
    if size == 0 {
        send(conversation, &format!("{about}\n{words}"), None);
        return;
    }
    let shown = draft.id.clone();
    let attachment = Attachment {
        width: snap.width,
        height: snap.height,
        ..media::describe(conversation, &draft.id, Kind::Image, "anh-nhanh.jpg", &snap.mime, size)
    };
    post(conversation, Message { attachment: Some(attachment), ..draft });
    send(conversation, words, Some(shown));
}

/// Gives up a message that was not sent.
pub(crate) fn discard(conversation: &str, id: &str) {
    with_thread(conversation, |thread| thread.messages.retain(|m| m.id != id || m.seq.is_some()));
    media::forget(id);
    save_unsent();
}

/// Sends a failed message again, under the id it had.
pub(crate) fn retry(conversation: &str, id: &str) {
    let failed = with_thread(conversation, |thread| {
        thread.set_delivery(id, Delivery::Failed, Delivery::Sending)
    });
    if failed {
        save_unsent();
        enqueue(conversation, id.to_owned());
    }
}

fn enqueue(conversation: &str, id: String) {
    let outbox = chats().with_untracked(|chats| chats.outbox.clone());
    if let Some(outbox) = outbox {
        let _ = outbox.try_send((conversation.to_owned(), id));
    }
}

fn with_thread<T>(conversation: &str, f: impl FnOnce(&mut Thread) -> T) -> T {
    let mut result = None;
    chats().update(|chats| {
        result = Some(f(chats.threads.entry(conversation.to_owned()).or_default()));
    });
    result.expect("update runs its closure")
}

/// Makes a conversation's thread, from what the device kept of it.
fn open_thread(conversation: &str) {
    if chats().with_untracked(|chats| chats.threads.contains_key(conversation)) {
        return;
    }
    let rows = cache::thread(conversation);
    learn_names(&rows);
    chats().update(|chats| {
        chats.threads.insert(conversation.to_owned(), Thread::copy(rows));
    });
}

fn save_list() {
    chats().with_untracked(|chats| {
        if let Some(list) = &chats.conversations {
            cache::save_list(list);
        }
    });
}

fn save_thread(conversation: &str) {
    chats().with_untracked(|chats| {
        let Some(thread) = chats.threads.get(conversation) else {
            return;
        };
        let rows: Vec<Row> = thread.messages.iter().filter_map(|m| {
            Some(Row {
                id: m.id.clone(),
                seq: m.seq?,
                conversation_id: conversation.to_owned(),
                sender_id: m.sender_id.clone(),
                body: m.body.to_string(),
                created_at: m.created_at.clone(),
                deleted_at: m.recalled.then(|| m.created_at.clone()),
                reply_to: m.reply_to.clone(),
                reactions: m.reactions.clone(),
                attachment: m.attachment.clone(),
                is_event: m.is_event,
                edited_at: m.edited.then(|| m.created_at.clone()),
                forwarded: m.forwarded,
                expires_at: m.expires_at.clone(),
                poll: m.poll,
                votes: m.votes.clone(),
                picked: Some(m.picked.clone()),
                answer: None,
                mentions: m.mentions.clone(),
                reminder: m.reminder,
                album: m.album.clone(),
                sticker: m.sticker.clone(),
                once: m.once,
                opened: m.opened,
                sender: chats.names.get(&m.sender_id).map(|name| SenderName { display_name: name.clone() }),
            })
        }).collect();
        cache::save_thread(conversation, &rows);
    });
}

fn save_unsent() {
    chats().with_untracked(|chats| {
        let mut unsent: Vec<Unsent> = chats.threads.iter().flat_map(|(conversation, thread)| {
            thread.messages.iter().filter(|m| m.seq.is_none()).map(|m| Unsent {
                id: m.id.clone(),
                conversation: conversation.clone(),
                body: m.body.to_string(),
                reply_to: m.reply_to.clone(),
                attachment: m.attachment.clone(),
                forwarded: m.forwarded,
                copy_of: m.copy_of.clone(),
                poll: m.poll,
                mentions: m.mentions.clone(),
                album: m.album.clone(),
                sticker: m.sticker.clone(),
                silent: m.silent,
                once: m.once,
                created_at: m.created_at.clone(),
                refused: m.delivery == Delivery::Failed,
            })
        }).collect();
        unsent.sort_by(|a, b| a.created_at.cmp(&b.created_at));
        cache::save_unsent(&unsent);
    });
}

/// What the list keeps is worded when it comes.
fn follow_language() {
    let before = std::cell::Cell::new(None);
    effect(move || {
        let now = language::shows();
        if before.replace(Some(now)).is_some_and(|was| was != now) {
            spawn(refresh_conversations());
        }
    });
}

/// Shows what an earlier run left, and queues what it could not send.
fn restore() {
    hidden::restore();
    // Before the list: a chat is known to be secret by it.
    secret::restore();
    labels::restore();
    if let Some(mut list) = cache::list() {
        list.iter_mut().for_each(|c| language::title(&mut c.title));
        chats().update(|chats| chats.conversations = Some(list));
    }
    resume(cache::unsent());
}

/// Shows messages that were not sent, and queues those that may be yet.
fn resume(unsent: Vec<Unsent>) {
    for unsent in unsent {
        open_thread(&unsent.conversation);
        // It was sent, and whoever sent it stopped before hearing so.
        if with_thread(&unsent.conversation, |thread| thread.messages.iter().any(|m| m.id == unsent.id)) {
            continue;
        }
        let message = Message {
            id: unsent.id.clone(),
            created_at: unsent.created_at,
            attachment: unsent.attachment,
            forwarded: unsent.forwarded,
            copy_of: unsent.copy_of,
            poll: unsent.poll,
            mentions: unsent.mentions,
            album: unsent.album,
            sticker: unsent.sticker,
            silent: unsent.silent,
            once: unsent.once,
            delivery: if unsent.refused { Delivery::Failed } else { Delivery::Sending },
            ..Message::draft(session::user_id(), &unsent.body, unsent.reply_to)
        };
        with_thread(&unsent.conversation, |thread| thread.messages.push(message));
        if !unsent.refused {
            enqueue(&unsent.conversation, unsent.id);
        }
    }
}

/// The app sends what bubbles that are gone left: whenever it is in front, and
/// when one stops, which is after the app opened in its place.
fn follow_bubbles() {
    let take = || {
        untracked(|| {
            cache::take_from_bubbles(|unsent| {
                resume(unsent);
                save_unsent();
            });
        });
    };
    let stops = chat_head::stops();
    spawn(async move {
        while stops.recv().await.is_ok() {
            take();
        }
    });
    let active = computed(|| lifecycle() == Lifecycle::Active);
    effect(move || {
        if active.get() {
            take();
        }
    });
}

fn learn_names(rows: &[Row]) {
    chats().update(|chats| {
        for row in rows {
            if let Some(sender) = &row.sender {
                chats.names.insert(row.sender_id.clone(), sender.display_name.clone());
            }
        }
    });
}

/// Puts a stored message into its thread, if open, and the list's preview.
fn receive(row: Row) -> bool {
    let id = row.conversation_id.clone();
    later::sent(&id, &row.id);
    let mut known = false;
    let me = session::user_id();
    chats().update(|chats| {
        if let Some(list) = &mut chats.conversations
            && let Some(at) = list.iter().position(|c| c.id == row.conversation_id)
        {
            let mut conversation = list.remove(at);
            conversation.last_body = Some(db::summary(&row.body, row.attachment.as_ref(), row.poll));
            // Unknown until somebody asks: a new member of the group.
            let name = chats.names.get(&row.sender_id).cloned();
            known = !conversation.is_group || row.sender_id == me || name.is_some();
            conversation.last_sender_name = untracked(|| people::nickname(&row.sender_id)).or(name);
            conversation.last_deleted = false;
            conversation.last_event = row.is_event;
            if (row.sender_id != me || row.reminder) && !row.is_event {
                conversation.unread += 1;
                conversation.mentioned |= row.mentions.contains(&me);
            }
            conversation.last_sender_id = Some(row.sender_id.clone());
            conversation.last_at.clone_from(&row.created_at);
            // Under those kept on top, unless it is one of them.
            let top = if conversation.pinned { 0 } else { list.iter().take_while(|c| c.pinned).count() };
            list.insert(top, conversation);
        }
        // What they were writing is here.
        chats.typing.retain(|(c, user, _)| *c != row.conversation_id || *user != row.sender_id);
        if let Some(thread) = chats.threads.get_mut(&row.conversation_id) {
            thread.merge(vec![row]);
        }
    });
    save_list();
    save_thread(&id);
    known
}

// --- Staying in step --------------------------------------------------------

/// The messages and snaps whose files are nowhere but on this device.
pub(crate) fn unsent_files() -> Vec<String> {
    let messages = cache::all_unsent().into_iter().map(|unsent| unsent.id);
    messages.chain(snaps::leaving::unsent_files()).collect()
}

/// Sends queued messages and follows the server while its owner lives.
pub(crate) fn run() {
    follow_language();
    let (outbox, queued) = async_channel::unbounded::<(String, String)>();
    chats().update(|chats| chats.outbox = Some(outbox));
    let whole = !chat_head::here();
    if whole {
        media::trim(&unsent_files());
    }
    media::run();
    drafts::run();
    wallpaper::restore();
    restore();
    if whole {
        follow_bubbles();
    }
    expiry::follow();
    clear::run();
    gallery::run();
    spawn(async move {
        while let Ok((conversation, id)) = queued.recv().await {
            deliver(&conversation, &id).await;
        }
    });

    // Tests have no server to connect to: they load the list once.
    if cfg!(test) {
        spawn(async move {
            let _ = refresh_all().await;
        });
        return;
    }
    let (token_sender, tokens) = async_channel::unbounded();
    let (event_sender, events) = async_channel::unbounded();
    // Owned by the effect: signing out drops it, which ends the connection.
    effect(move || {
        if let Some(token) = session::current_token() {
            let _ = token_sender.try_send(token);
        }
    });
    realtime::start(&session::user_id(), tokens, event_sender);
    // Each is shown for the same time, so they end in the order they came.
    let (typing_sender, typed) = async_channel::unbounded::<(u64, f64)>();
    spawn(async move {
        while let Ok((number, until)) = typed.recv().await {
            timer(Duration::from_secs_f64((until - unix_ms()).max(0.0) / 1000.0)).await;
            if chats().with_untracked(|chats| chats.typing.iter().any(|(.., n)| *n == number)) {
                chats().update(|chats| chats.typing.retain(|(.., n)| *n != number));
            }
        }
    });
    spawn(async move {
        // The list shows without waiting for the socket.
        let _ = refresh_all().await;
        if whole && let Err(error) = delete_lost_files().await {
            log::warn!("files without a message stay: {error:?}");
        }
        let mut pending = VecDeque::new();
        loop {
            let event = match pending.pop_front() {
                Some(event) => event,
                None => match events.recv().await {
                    Ok(event) => opened(event),
                    Err(_) => return,
                },
            };
            match event {
                Event::Call(id) => call::told(&id),
                Event::Snaps => refresh_snaps().await,
                Event::Subscribed => {
                    call::check();
                    catch_up().await;
                    chats().update(|chats| chats.online = true);
                }
                Event::Lost => chats().update(|chats| chats.online = false),
                Event::Typing { conversation, user } => {
                    chats().update(|chats| {
                        chats.typed += 1;
                        chats.typing.retain(|(c, u, _)| *c != conversation || *u != user);
                        chats.typing.push((conversation, user, chats.typed));
                    });
                    let number = chats().with_untracked(|chats| chats.typed);
                    let until = unix_ms() + TYPING_SHOWN.as_secs_f64() * 1000.0;
                    let _ = typing_sender.try_send((number, until));
                }
                // A new conversation, or a sender whose name is not known.
                Event::Inserted(row) => {
                    let conversation = row.conversation_id.clone();
                    let known = receive(row);
                    let _ = load_quotes(&conversation).await;
                    if !known {
                        let _ = refresh_conversations().await;
                        if self::conversation(&conversation).is_some_and(|c| c.is_group) {
                            let _ = refresh_members(&conversation).await;
                        }
                    }
                }
                // Realtime does not know the text: the server is asked for it. A
                // message that cannot be had now comes with the next sync.
                Event::Sealed { id, new } => {
                    let found = RefCell::new(None);
                    until_reached(|| async {
                        let token = session::token().await?;
                        *found.borrow_mut() = rows::by_id(&token, std::slice::from_ref(&id)).await?.pop();
                        Ok(())
                    })
                    .await;
                    if let Some(row) = found.into_inner() {
                        pending.push_front(if new { Event::Inserted(row) } else { Event::Updated(row) });
                    }
                }
                Event::Updated(row) => {
                    let id = row.conversation_id.clone();
                    let recalled = row.deleted_at.is_some();
                    // What the list says of it may be another.
                    let listed = recalled || row.edited_at.is_some();
                    if recalled {
                        media::forget(&row.id);
                    }
                    chats().update(|chats| {
                        if let Some(quote) = chats.quotes.get_mut(&row.id) {
                            *quote = Some(quote_of(row.clone()));
                        }
                        if let Some(thread) = chats.threads.get_mut(&id) {
                            thread.update(vec![row]);
                        }
                    });
                    save_thread(&id);
                    if listed {
                        let _ = refresh_conversations().await;
                    }
                }
                Event::Changed => {
                    // Several changes in a row are one fetch.
                    while let Ok(next) = events.try_recv() {
                        if next != Event::Changed {
                            pending.push_back(opened(next));
                            break;
                        }
                    }
                    let _ = refresh_all().await;
                    refresh_open_members().await;
                    later::refresh_all().await;
                }
            }
        }
    });
}

/// An event as the server sent it, its message opened if it is of a secret chat.
fn opened(mut event: Event) -> Event {
    if let Event::Inserted(row) | Event::Updated(row) = &mut event {
        secret::open_rows(std::slice::from_mut(row));
    }
    event
}

/// Fetches what was missed while disconnected. Events wait meanwhile, so
/// that a cursor never passes a message that is still missing.
async fn catch_up() {
    until_reached(refresh_all).await;
    refresh_open_members().await;
    later::refresh_all().await;
    refresh_snaps().await;
    let open: Vec<String> =
        chats().with_untracked(|chats| chats.threads.keys().cloned().collect());
    for conversation in open {
        until_reached(|| sync_thread(&conversation)).await;
        until_reached(|| sync_changed(&conversation)).await;
    }
}

async fn refresh_snaps() {
    if let Err(error) = snaps::refresh().await {
        log::warn!("the snaps are not known: {error:?}");
    }
}

async fn refresh_all() -> Result<(), ApiError> {
    refresh_conversations().await?;
    if let Err(error) = stars::refresh().await {
        log::warn!("the user's labels, stars and hidden chats are not known: {error:?}");
    }
    if let Err(error) = quiet::refresh().await {
        log::warn!("whether notifications are off is not known: {error:?}");
    }
    people::refresh().await
}

async fn refresh_open_members() {
    let open: Vec<String> =
        chats().with_untracked(|chats| chats.members.keys().cloned().collect());
    for conversation in open {
        let _ = refresh_members(&conversation).await;
    }
}

/// Deletes the files of the user's messages that are gone (self-deleted, or in
/// a group that ended): the database cannot.
async fn delete_lost_files() -> Result<(), ApiError> {
    let token = session::token().await?;
    let mut lost = db::lost_files(&token).await?;
    let unsent: Vec<String> = cache::all_unsent().into_iter().filter_map(|m| Some(m.attachment?.path)).collect();
    lost.retain(|path| !unsent.contains(path));
    if lost.is_empty() {
        return Ok(());
    }
    storage::delete(&token, Bucket::Media, &lost).await
}

async fn sync_changed(conversation: &str) -> Result<(), ApiError> {
    let rows = rows::changed(&session::token().await?, conversation).await?;
    take_changes(conversation, rows);
    Ok(())
}

async fn until_reached<F: Future<Output = Result<(), ApiError>>>(request: impl Fn() -> F) {
    while let Err(error) = request().await {
        if !error.is_temporary() {
            log::warn!("catching up failed: {error:?}");
            return;
        }
        timer(Duration::from_secs(3)).await;
    }
}

/// Finds out what the video of a message to be sent is, and makes it smaller.
async fn look_into(conversation: &str, id: &str) {
    let unsent = || {
        chats().with_untracked(|chats| {
            let message = chats.threads.get(conversation)?.messages.iter().find(|m| m.id == id)?;
            message.attachment.clone().filter(|_| message.seq.is_none() && message.copy_of.is_none())
        })
    };
    let replace = |video: Attachment| {
        with_thread(conversation, |thread| {
            if let Some(message) = thread.messages.iter_mut().find(|m| m.id == id) {
                message.attachment = Some(video);
            }
        });
        save_unsent();
    };
    // Shown as a video while it is made smaller.
    if let Some(attachment) = unsent()
        && let Some(video) = media::looked_at(&attachment).await
    {
        replace(video);
    }
    if let Some(attachment) = unsent()
        && let Some(video) = media::shrunk(&attachment).await
    {
        replace(video);
    }
}

/// Sends one message, again and again while the server cannot be reached: the
/// ones after it wait, so that they arrive in the order they were written.
async fn deliver(conversation: &str, id: &str) {
    let mut faults = 0;
    let mut uploaded = false;
    look_into(conversation, id).await;
    loop {
        let unsent = chats().with_untracked(|chats| {
            let messages = &chats.threads.get(conversation)?.messages;
            messages.iter().find(|m| m.id == id && m.seq.is_none()).cloned()
        });
        // Given up, or stored by an attempt whose answer was lost.
        let Some(message) = unsent else {
            return;
        };
        if message.copy_of.is_none() && message.attachment.as_ref().is_some_and(media::is_too_large) {
            with_thread(conversation, |thread| thread.set_delivery(id, message.delivery, Delivery::Failed));
            save_unsent();
            return;
        }
        let sent = async {
            let token = session::token().await?;
            let attachment = message.attachment.as_ref();
            if let Some(attachment) = attachment.filter(|_| !uploaded) {
                // Before its bytes leave the device: sealed for a secret chat, and
                // only then.
                let (secret, opens) = untracked(|| (secret::is(conversation), secret::opens(conversation)));
                if secret != attachment.key.is_some() || secret != opens {
                    return Err(ApiError::Refused { status: 400, code: "secret_shut".to_owned() });
                }
                match &message.copy_of {
                    Some(from) => storage::copy(&token, from, &attachment.path).await?,
                    None => media::upload(&token, attachment).await?,
                }
                uploaded = true;
            }
            let new = NewMessage {
                id,
                conversation,
                body: &message.body,
                reply_to: message.reply_to.as_deref(),
                attachment,
                forwarded: message.forwarded,
                poll: message.poll,
                mentions: &message.mentions,
                album: message.album.as_deref(),
                sticker: message.sticker.as_deref(),
                silent: message.silent,
                once: message.once,
            };
            rows::send(&token, new).await
        }
        .await;
        let error = match sent {
            Ok(row) => {
                // Pictures and voices show from the device; files do not.
                match &row.attachment {
                    Some(_) if row.once => media::forget(id),
                    Some(file) if file.kind == Kind::File && !file.is_video() => media::forget(id),
                    // A forwarded one could not be fetched before it was there.
                    Some(file) => media::want_again(file),
                    None => {}
                }
                receive(row);
                save_unsent();
                return;
            }
            Err(error) => error,
        };
        log::warn!("a message was not sent: {error:?}");
        // A server that keeps failing on one message must not hold the rest.
        faults += u32::from(error != ApiError::Network);
        let again = error.is_temporary() && faults < 5;
        let state = if again { Delivery::Waiting } else { Delivery::Failed };
        with_thread(conversation, |thread| {
            thread.set_delivery(id, message.delivery, state);
        });
        save_unsent();
        if !again {
            return;
        }
        timer(RETRY).await;
    }
}

#[cfg(test)]
mod tests {
    use super::chosen;

    #[test]
    fn a_poll_takes_one_choice_or_several() {
        assert_eq!(chosen(&[1], 0, false), [0]);
        assert_eq!(chosen(&[1], 0, true), [0, 1]);
        assert!(chosen(&[1], 1, false).is_empty());
        assert_eq!(chosen(&[0, 1], 1, true), [0]);
    }
}
