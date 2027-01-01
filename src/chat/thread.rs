//! The messages of one conversation, in order and each once.

use std::collections::BTreeMap;

use nsh_core::prelude::SharedString;

use crate::{
    session,
    supabase::db::{Attachment, Kind, Poll, Row},
    ui,
};

/// How far before the cursor a sync starts: two messages stored at the same
/// moment can become visible in the other order than their numbers.
const OVERLAP: i64 = 20;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Delivery {
    Sending,
    /// Not reached the server; tried again by itself.
    Waiting,
    /// Refused.
    Failed,
    Sent,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Message {
    pub(crate) id: String,
    /// The server's number; none until stored.
    pub(crate) seq: Option<i64>,
    pub(crate) sender_id: String,
    pub(crate) body: SharedString,
    pub(crate) created_at: String,
    pub(crate) delivery: Delivery,
    /// Taken back by its sender.
    pub(crate) recalled: bool,
    /// The message this one answers.
    pub(crate) reply_to: Option<String>,
    /// Emoji by user id.
    pub(crate) reactions: BTreeMap<String, String>,
    pub(crate) attachment: Option<Attachment>,
    /// A line about the group: its sender did what the body says.
    pub(crate) is_event: bool,
    /// Its words were changed after it was sent.
    pub(crate) edited: bool,
    pub(crate) forwarded: bool,
    /// The file it forwards, to be copied when it is sent.
    pub(crate) copy_of: Option<String>,
    /// When it deletes itself.
    pub(crate) expires_at: Option<String>,
    pub(crate) poll: Option<Poll>,
    /// The options each user chose, counted from 0.
    /// By user id, or by a number where a poll hides who chose what.
    pub(crate) votes: BTreeMap<String, Vec<usize>>,
    /// What the user chose in such a poll.
    pub(crate) picked: Vec<usize>,
    /// The people it names, by id.
    pub(crate) mentions: Vec<String>,
    /// The user's own words, which it was time to be told of.
    pub(crate) reminder: bool,
    /// Shared by pictures sent together.
    pub(crate) album: Option<String>,
    /// The name of the sticker it shows as.
    pub(crate) sticker: Option<String>,
    /// Of one not sent yet: whether it is to notify nobody.
    pub(crate) silent: bool,
    /// A picture that is seen once.
    pub(crate) once: bool,
    /// Whether the user saw it; of an own one, whether anybody did.
    pub(crate) opened: bool,
}

/// What a message is in the pictures sent with it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Album {
    /// It stands alone.
    No,
    /// It shows in the album of a later one.
    Within,
    /// The last one, which shows them all: their ids, in order.
    Whole(Vec<String>),
}

impl Message {
    pub(crate) fn draft(sender_id: String, body: &str, reply_to: Option<String>) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            seq: None,
            sender_id,
            body: body.to_owned().into(),
            created_at: chrono::Utc::now().to_rfc3339(),
            delivery: Delivery::Sending,
            recalled: false,
            reply_to,
            reactions: BTreeMap::new(),
            attachment: None,
            is_event: false,
            edited: false,
            forwarded: false,
            copy_of: None,
            expires_at: None,
            poll: None,
            votes: BTreeMap::new(),
            picked: Vec::new(),
            mentions: Vec::new(),
            reminder: false,
            album: None,
            sticker: None,
            silent: false,
            once: false,
            opened: false,
        }
    }

    /// The options the user chose in its poll.
    pub(crate) fn chosen(&self) -> &[usize] {
        if self.poll.is_some_and(|poll| poll.hidden) {
            return &self.picked;
        }
        self.votes.get(&session::user_id()).map_or(&[], Vec::as_slice)
    }

    /// Whether `next` shows in one album with this one before it.
    fn joins(&self, next: &Self) -> bool {
        let picture =
            |m: &Self| !m.recalled && m.attachment.as_ref().is_some_and(|file| file.kind == Kind::Image);
        self.album.is_some()
            && self.album == next.album
            && self.sender_id == next.sender_id
            && picture(self)
            && picture(next)
            && ui::day(&self.created_at) == ui::day(&next.created_at)
    }
}

impl From<Row> for Message {
    fn from(row: Row) -> Self {
        Self {
            id: row.id,
            seq: Some(row.seq),
            sender_id: row.sender_id,
            body: row.body.into(),
            created_at: row.created_at,
            delivery: Delivery::Sent,
            recalled: row.deleted_at.is_some(),
            reply_to: row.reply_to,
            reactions: row.reactions,
            attachment: row.attachment,
            is_event: row.is_event,
            edited: row.edited_at.is_some(),
            forwarded: row.forwarded,
            copy_of: None,
            expires_at: row.expires_at,
            poll: row.poll.map(|poll| Poll { answer: poll.answer.or(row.answer), ..poll }),
            votes: row.votes,
            picked: row.picked.unwrap_or_default(),
            mentions: row.mentions,
            reminder: row.reminder,
            album: row.album,
            sticker: row.sticker,
            silent: false,
            once: row.once,
            opened: row.opened,
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct Thread {
    pub(crate) messages: Vec<Message>,
    /// Everything up to this number was fetched. Only a sync moves it: an
    /// own message sent while disconnected must not hide the ones missed.
    pub(crate) cursor: Option<i64>,
    pub(crate) has_older: bool,
    /// Up to here the messages are this device's copy, until the first sync.
    copied_to: i64,
}

pub(crate) fn resume_after(cursor: i64) -> i64 {
    cursor - OVERLAP
}

impl Thread {
    /// How the message at this place shows with those around it.
    pub(crate) fn album(&self, index: usize) -> Album {
        let joined = |at: usize| match (self.messages.get(at), self.messages.get(at + 1)) {
            (Some(message), Some(next)) => message.joins(next),
            _ => false,
        };
        if joined(index) {
            return Album::Within;
        }
        let first = (0..index).rev().take_while(|at| joined(*at)).last();
        first.map_or(Album::No, |first| {
            Album::Whole(self.messages[first..=index].iter().map(|m| m.id.clone()).collect())
        })
    }

    /// What was kept on the device, to show until the first sync.
    pub(crate) fn copy(rows: Vec<Row>) -> Self {
        let mut thread = Self::default();
        thread.merge(rows);
        thread.copied_to = thread.newest().unwrap_or(0);
        thread
    }

    /// Forgets what the server has, to load it anew.
    pub(crate) fn forget(&mut self) {
        self.messages.retain(|message| message.seq.is_none());
        self.cursor = None;
        self.copied_to = 0;
    }

    /// The oldest stored message's number.
    pub(crate) fn oldest(&self) -> Option<i64> {
        self.messages.iter().find_map(|message| message.seq)
    }

    /// Adds stored messages, replacing drafts and copies by id.
    pub(crate) fn merge(&mut self, rows: Vec<Row>) {
        for row in rows {
            let message = Message::from(row);
            match self.messages.iter_mut().find(|m| m.id == message.id) {
                Some(known) => *known = message,
                None => self.messages.push(message),
            }
        }
        // Stable: unsent messages stay last, in the order they were written.
        self.messages.sort_by_key(|message| message.seq.unwrap_or(i64::MAX));
    }

    /// Takes over changes to messages that are here already.
    pub(crate) fn update(&mut self, rows: Vec<Row>) {
        for row in rows {
            if let Some(known) = self.messages.iter_mut().find(|m| m.id == row.id) {
                *known = row.into();
            }
        }
    }

    /// The newest stored message's number.
    pub(crate) fn newest(&self) -> Option<i64> {
        self.messages.iter().rev().find_map(|message| message.seq)
    }

    /// Merges a synced page. Whether the cursor moved.
    pub(crate) fn synced(&mut self, rows: Vec<Row>) -> bool {
        let last = rows.iter().map(|row| row.seq).max().unwrap_or(0);
        if self.cursor.is_none() {
            // The copy may hold what is gone since; the page is the truth.
            let known = last.max(self.copied_to);
            self.messages.retain(|m| m.seq.is_none_or(|seq| seq > known));
        }
        self.merge(rows);
        let advanced = self.cursor.is_none_or(|cursor| last > cursor);
        if advanced {
            self.cursor = Some(last);
        }
        advanced
    }

    /// Changes a message's state if it is `from`. Whether it was.
    pub(crate) fn set_delivery(&mut self, id: &str, from: Delivery, to: Delivery) -> bool {
        match self.messages.iter_mut().find(|m| m.id == id && m.delivery == from) {
            Some(message) => {
                message.delivery = to;
                true
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, seq: i64) -> Row {
        Row {
            id: id.to_owned(),
            seq,
            conversation_id: "c".to_owned(),
            sender_id: "u".to_owned(),
            body: id.to_owned(),
            created_at: String::new(),
            deleted_at: None,
            reply_to: None,
            reactions: BTreeMap::new(),
            attachment: None,
            is_event: false,
            edited_at: None,
            forwarded: false,
            expires_at: None,
            poll: None,
            votes: BTreeMap::new(),
            picked: None,
            answer: None,
            mentions: Vec::new(),
            reminder: false,
            album: None,
            sticker: None,
            once: false,
            opened: false,
            sender: None,
        }
    }

    #[test]
    fn pictures_sent_together_show_as_one() {
        let picture = |id: &str, seq: i64, album: Option<&str>| Row {
            attachment: Some(Attachment {
                kind: Kind::Image,
                path: format!("c/{id}"),
                name: "a.jpg".to_owned(),
                size: 1.0,
                mime: "image/jpeg".to_owned(),
                width: None,
                height: None,
                duration: None,
                key: None,
            }),
            album: album.map(str::to_owned),
            ..row(id, seq)
        };
        let mut thread = Thread::default();
        thread.merge(vec![
            picture("a", 1, Some("x")),
            picture("b", 2, Some("x")),
            picture("c", 3, Some("x")),
            picture("d", 4, Some("y")),
            row("e", 5),
            picture("f", 6, None),
            picture("g", 7, None),
        ]);
        let whole = |ids: &[&str]| Album::Whole(ids.iter().map(|id| (*id).to_owned()).collect());
        assert_eq!(thread.album(0), Album::Within);
        assert_eq!(thread.album(1), Album::Within);
        assert_eq!(thread.album(2), whole(&["a", "b", "c"]));
        assert!((3..8).all(|at| thread.album(at) == Album::No));
        // One that is taken back shows as that, between the others.
        thread.messages[1].recalled = true;
        assert!((0..3).all(|at| thread.album(at) == Album::No));
        thread.messages[1].recalled = false;
        thread.messages.remove(0);
        assert_eq!(thread.album(1), whole(&["b", "c"]));
    }

    fn ids(thread: &Thread) -> Vec<&str> {
        thread.messages.iter().map(|m| m.id.as_str()).collect()
    }

    #[test]
    fn messages_are_ordered_and_each_shown_once() {
        let mut thread = Thread::default();
        thread.merge(vec![row("c", 3), row("a", 1)]);
        thread.merge(vec![row("b", 2), row("c", 3)]);
        assert_eq!(ids(&thread), ["a", "b", "c"]);
        assert_eq!(thread.oldest(), Some(1));
    }

    #[test]
    fn a_draft_stays_last_until_its_stored_row_replaces_it() {
        let mut thread = Thread::default();
        let draft = Message::draft("u".to_owned(), "hi", None);
        let id = draft.id.clone();
        thread.messages.push(draft);
        thread.merge(vec![row("other", 5)]);
        assert_eq!(ids(&thread), ["other", id.as_str()]);
        thread.merge(vec![row(&id, 4)]);
        assert_eq!(ids(&thread), [id.as_str(), "other"]);
        assert_eq!(thread.messages[0].delivery, Delivery::Sent);
    }

    #[test]
    fn only_a_sync_moves_the_cursor() {
        let mut thread = Thread::default();
        assert!(thread.synced(vec![row("a", 10)]));
        // Sent while disconnected; 11 to 29 are still missing.
        thread.merge(vec![row("mine", 30)]);
        assert_eq!(thread.cursor, Some(10));
        assert!(!thread.synced(vec![row("a", 10)]));
    }

    #[test]
    fn a_recall_changes_only_what_is_here() {
        let mut thread = Thread::default();
        thread.merge(vec![row("a", 1)]);
        let recalled = |id, seq| Row { deleted_at: Some("now".to_owned()), body: String::new(), ..row(id, seq) };
        thread.update(vec![recalled("a", 1), recalled("unknown", 2)]);
        assert_eq!(ids(&thread), ["a"]);
        assert!(thread.messages[0].recalled);
    }

    #[test]
    fn the_first_sync_replaces_the_copy_but_not_what_is_newer() {
        let mut thread = Thread::copy(vec![row("gone", 1), row("a", 2)]);
        thread.messages.push(Message::draft("u".to_owned(), "hi", None));
        thread.merge(vec![row("live", 9)]);
        thread.synced(vec![row("a", 2), row("b", 5)]);
        assert_eq!(ids(&thread)[..3], ["a", "b", "live"]);
        assert_eq!(thread.messages.len(), 4);
        let mut emptied = Thread::copy(vec![row("gone", 7)]);
        emptied.synced(Vec::new());
        assert!(emptied.messages.is_empty());
    }

    #[test]
    fn an_empty_conversation_counts_as_synced() {
        let mut thread = Thread::default();
        assert!(thread.synced(Vec::new()));
        assert_eq!(thread.cursor, Some(0));
    }
}
