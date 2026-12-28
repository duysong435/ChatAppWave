//! The conversations and messages on this device, and what keeps them in
//! step with the server.

mod cache;
mod thread;

use std::{
    collections::{HashMap, VecDeque},
    time::Duration,
};

use async_channel::Sender;
use nsh_core::prelude::*;

use cache::Unsent;
pub(crate) use thread::{Delivery, Message};
use thread::Thread;

use crate::{
    nav, people, session,
    supabase::{
        ApiError,
        db::{self, Conversation, Member, Row, Sender as SenderName},
        realtime::{self, Event},
    },
    ui,
};

/// What a reply shows of the message it answers.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Quote {
    pub(crate) sender_id: String,
    pub(crate) body: String,
    pub(crate) recalled: bool,
}

/// Between two attempts to send a message.
const RETRY: Duration = Duration::from_secs(5);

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
    online: bool,
    /// Messages to send, in order. One worker takes them, so that leaving
    /// the page does not stop a message halfway.
    outbox: Option<Sender<(String, String)>>,
}

fn chats() -> Signal<Chats> {
    global::<Chats>()
}

pub(crate) fn reset() {
    chats().set(Chats::default());
    cache::clear();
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

pub(crate) fn conversation_ids() -> Vec<String> {
    chats().with(|chats| {
        chats.conversations.iter().flatten().map(|c| c.id.clone()).collect()
    })
}

pub(crate) fn conversation_at(index: usize) -> Option<Conversation> {
    chats().with(|chats| chats.conversations.as_ref()?.get(index).cloned())
}

/// One conversation (tracked where it is read).
pub(crate) fn conversation(id: &str) -> Option<Conversation> {
    chats().with(|chats| chats.conversations.iter().flatten().find(|c| c.id == id).cloned())
}

pub(crate) fn members(conversation: &str) -> Vec<Member> {
    chats().with(|chats| chats.members.get(conversation).cloned().unwrap_or_default())
}

pub(crate) fn name_of(user_id: &str) -> String {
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
        let last = thread.messages.iter().rposition(|m| m.sender_id == me && m.seq.is_some());
        last == Some(index) && thread.messages[index].seq.is_some_and(|seq| seq <= read)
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
                sender_id: m.sender_id.clone(),
                body: m.body.to_string(),
                recalled: m.recalled,
            }),
            None => chats.quotes.get(id).cloned().flatten(),
        }
    })
}

/// How a conversation calls one of its people.
pub(crate) fn who(conversation: &str, user_id: &str) -> String {
    if user_id == session::user_id() {
        return "Bạn".to_owned();
    }
    match name_of(user_id) {
        name if !name.is_empty() => name,
        _ => self::conversation(conversation).filter(|c| !c.is_group).map(|c| c.title).unwrap_or_default(),
    }
}

// --- Changing ---------------------------------------------------------------

pub(crate) async fn refresh_conversations() -> Result<(), ApiError> {
    let token = session::token().await?;
    let list = db::conversations(&token).await?;
    if session::signed_in() {
        let ids: Vec<String> = list.iter().map(|c| c.id.clone()).collect();
        batch(|| {
            // Out of a group: nothing of it stays, nor its pages.
            chats().update(|chats| {
                chats.conversations = Some(list);
                chats.threads.retain(|id, _| ids.contains(id));
                chats.members.retain(|id, _| ids.contains(id));
            });
            nav::keep_conversations(&ids);
        });
        save_list();
        save_unsent();
    }
    Ok(())
}

pub(crate) async fn refresh_members(conversation: &str) -> Result<(), ApiError> {
    let list = db::members(&session::token().await?, conversation).await?;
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
        }
    });
    Ok(())
}

/// Takes back an own message for everybody.
pub(crate) async fn recall(conversation: &str, id: &str) -> Result<(), ApiError> {
    let token = session::token().await?;
    db::recall_message(&token, id).await?;
    let rows = db::recalled(&token, conversation).await?;
    learn_names(&rows);
    with_thread(conversation, |thread| thread.update(rows));
    save_thread(conversation);
    refresh_conversations().await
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
            None => db::messages_before(&token, conversation, None).await?,
            Some(cursor) => {
                db::messages_after(&token, conversation, thread::resume_after(cursor)).await?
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
    let rows = db::messages_before(&token, conversation, Some(oldest)).await?;
    learn_names(&rows);
    with_thread(conversation, |thread| {
        thread.has_older = rows.len() == db::PAGE;
        thread.merge(rows);
    });
    load_quotes(conversation).await
}

/// Fetches the answered messages that are not in the thread.
async fn load_quotes(conversation: &str) -> Result<(), ApiError> {
    let missing: Vec<String> = chats().with_untracked(|chats| {
        let Some(thread) = chats.threads.get(conversation) else {
            return Vec::new();
        };
        let mut ids: Vec<String> = thread.messages.iter().filter_map(|m| m.reply_to.clone())
            .filter(|id| !chats.quotes.contains_key(id) && !thread.messages.iter().any(|m| m.id == *id))
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    });
    // An id is 36 characters: addresses stay short enough.
    for ids in missing.chunks(db::PAGE) {
        let rows = db::messages_by_id(&session::token().await?, ids).await?;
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
    Quote { sender_id: row.sender_id, body: row.body, recalled: row.deleted_at.is_some() }
}

/// Shows a message at once and queues it to be sent.
pub(crate) fn send(conversation: &str, body: &str, reply_to: Option<String>) {
    let body = body.trim();
    if body.is_empty() {
        return;
    }
    let message = Message::draft(session::user_id(), body, reply_to);
    let id = message.id.clone();
    with_thread(conversation, |thread| thread.messages.push(message));
    save_unsent();
    enqueue(conversation, id);
}

/// Gives up a message that was not sent.
pub(crate) fn discard(conversation: &str, id: &str) {
    with_thread(conversation, |thread| thread.messages.retain(|m| m.id != id || m.seq.is_some()));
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
                created_at: m.created_at.clone(),
                refused: m.delivery == Delivery::Failed,
            })
        }).collect();
        unsent.sort_by(|a, b| a.created_at.cmp(&b.created_at));
        cache::save_unsent(&unsent);
    });
}

/// Shows what an earlier run left, and queues what it could not send.
fn restore() {
    if let Some(list) = cache::list() {
        chats().update(|chats| chats.conversations = Some(list));
    }
    for unsent in cache::unsent() {
        open_thread(&unsent.conversation);
        let message = Message {
            id: unsent.id.clone(),
            created_at: unsent.created_at,
            delivery: if unsent.refused { Delivery::Failed } else { Delivery::Sending },
            ..Message::draft(session::user_id(), &unsent.body, unsent.reply_to)
        };
        with_thread(&unsent.conversation, |thread| thread.messages.push(message));
        if !unsent.refused {
            enqueue(&unsent.conversation, unsent.id);
        }
    }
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
    let mut known = false;
    let me = session::user_id();
    chats().update(|chats| {
        if let Some(list) = &mut chats.conversations
            && let Some(at) = list.iter().position(|c| c.id == row.conversation_id)
        {
            let mut conversation = list.remove(at);
            conversation.last_body = Some(row.body.clone());
            // Unknown until somebody asks: a new member of the group.
            let name = chats.names.get(&row.sender_id).cloned();
            known = !conversation.is_group || row.sender_id == me || name.is_some();
            conversation.last_sender_name = name;
            conversation.last_deleted = false;
            if row.sender_id != me {
                conversation.unread += 1;
            }
            conversation.last_sender_id = Some(row.sender_id.clone());
            conversation.last_at.clone_from(&row.created_at);
            list.insert(0, conversation);
        }
        if let Some(thread) = chats.threads.get_mut(&row.conversation_id) {
            thread.merge(vec![row]);
        }
    });
    save_list();
    save_thread(&id);
    known
}

// --- Staying in step --------------------------------------------------------

/// Sends queued messages and follows the server while its owner lives.
pub(crate) fn run() {
    let (outbox, queued) = async_channel::unbounded::<(String, String)>();
    chats().update(|chats| chats.outbox = Some(outbox));
    restore();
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
    realtime::start(tokens, event_sender);
    spawn(async move {
        // The list shows without waiting for the socket.
        let _ = refresh_all().await;
        let mut pending = VecDeque::new();
        loop {
            let event = match pending.pop_front() {
                Some(event) => event,
                None => match events.recv().await {
                    Ok(event) => event,
                    Err(_) => return,
                },
            };
            match event {
                Event::Subscribed => {
                    catch_up().await;
                    chats().update(|chats| chats.online = true);
                }
                Event::Lost => chats().update(|chats| chats.online = false),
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
                Event::Updated(row) => {
                    let id = row.conversation_id.clone();
                    chats().update(|chats| {
                        if let Some(quote) = chats.quotes.get_mut(&row.id) {
                            *quote = Some(quote_of(row.clone()));
                        }
                        if let Some(thread) = chats.threads.get_mut(&id) {
                            thread.update(vec![row]);
                        }
                    });
                    save_thread(&id);
                    let _ = refresh_conversations().await;
                }
                Event::Changed => {
                    // Several changes in a row are one fetch.
                    while let Ok(next) = events.try_recv() {
                        if next != Event::Changed {
                            pending.push_back(next);
                            break;
                        }
                    }
                    let _ = refresh_all().await;
                    refresh_open_members().await;
                }
            }
        }
    });
}

/// Fetches what was missed while disconnected. Events wait meanwhile, so
/// that a cursor never passes a message that is still missing.
async fn catch_up() {
    until_reached(refresh_all).await;
    refresh_open_members().await;
    let open: Vec<String> =
        chats().with_untracked(|chats| chats.threads.keys().cloned().collect());
    for conversation in open {
        until_reached(|| sync_thread(&conversation)).await;
        until_reached(|| sync_recalled(&conversation)).await;
    }
}

async fn refresh_all() -> Result<(), ApiError> {
    refresh_conversations().await?;
    people::refresh().await
}

async fn refresh_open_members() {
    let open: Vec<String> =
        chats().with_untracked(|chats| chats.members.keys().cloned().collect());
    for conversation in open {
        let _ = refresh_members(&conversation).await;
    }
}

async fn sync_recalled(conversation: &str) -> Result<(), ApiError> {
    let rows = db::recalled(&session::token().await?, conversation).await?;
    with_thread(conversation, |thread| thread.update(rows));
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

/// Sends one message, again and again while the server cannot be reached: the
/// ones after it wait, so that they arrive in the order they were written.
async fn deliver(conversation: &str, id: &str) {
    let mut faults = 0;
    loop {
        let unsent = chats().with_untracked(|chats| {
            let messages = &chats.threads.get(conversation)?.messages;
            messages.iter().find(|m| m.id == id && m.seq.is_none()).cloned()
        });
        // Given up, or stored by an attempt whose answer was lost.
        let Some(message) = unsent else {
            return;
        };
        let sent = async {
            let token = session::token().await?;
            db::send_message(&token, id, conversation, &message.body, message.reply_to.as_deref()).await
        }
        .await;
        let error = match sent {
            Ok(row) => {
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
