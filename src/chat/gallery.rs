//! Sends pictures and videos chosen from the device's gallery. They are copied one
//! after the other apart from the page they were chosen on, which may be closed by
//! then.

use async_channel::{Receiver, Sender};
use nsh_core::prelude::*;

use super::{Message, post};
use crate::{
    gallery::{self, Item},
    media, session,
    supabase::db::Kind,
};

struct Job {
    conversation: String,
    items: Vec<Item>,
    reply_to: Option<String>,
    once: bool,
    words: String,
    silent: bool,
    done: Sender<bool>,
}

#[derive(Clone, Default)]
struct Queue(Option<Sender<Job>>);

/// Sends each as a message, pictures first and as an album, and `words` after them;
/// the first answers `reply_to`, and none notifies anybody if `silent`. Says in the end
/// whether all could be taken.
pub(crate) fn send_chosen(
    conversation: &str,
    items: Vec<Item>,
    reply_to: Option<String>,
    once: bool,
    words: String,
    silent: bool,
) -> Receiver<bool> {
    let (done, all) = async_channel::bounded(1);
    let job = Job { conversation: conversation.to_owned(), items, reply_to, once, words, silent, done };
    if let Some(queue) = global::<Queue>().with_untracked(|queue| queue.0.clone()) {
        let _ = queue.try_send(job);
    }
    all
}

pub(super) fn run() {
    let (sender, jobs) = async_channel::unbounded();
    global::<Queue>().set(Queue(Some(sender)));
    spawn(async move {
        while let Ok(job) = jobs.recv().await {
            let done = job.done.clone();
            let _ = done.try_send(send(job).await);
        }
    });
}

async fn send(Job { conversation, items, mut reply_to, once, words, silent, .. }: Job) -> bool {
    let (videos, pictures): (Vec<_>, Vec<_>) = items.into_iter().partition(Item::is_video);
    let album = (pictures.len() > 1).then(|| uuid::Uuid::new_v4().to_string());
    let mut all = true;
    // An album is only one while nothing comes between its pictures.
    for item in pictures.into_iter().chain(videos) {
        let draft = Message::draft(session::user_id(), "", None);
        let copied = match media::place(&draft.id) {
            Some(_) if item.size > gallery::most_bytes(&item) => None,
            Some(to) => gallery::copy(item.clone(), to).await,
            None => None,
        };
        let size = media::size(&draft.id);
        if !session::signed_in() {
            media::discard(&draft.id);
            return false;
        }
        let Some(copied) = copied.filter(|_| size > 0) else {
            media::discard(&draft.id);
            all = false;
            continue;
        };
        let kind = if item.is_video() { Kind::File } else { Kind::Image };
        let mime = media::video_type(&item.name).filter(|_| item.is_video()).unwrap_or(&copied.mime);
        let mut attachment = media::describe(&conversation, &draft.id, kind, &item.name, mime, size);
        attachment.width = copied.sides.map(|(width, _)| width);
        attachment.height = copied.sides.map(|(_, height)| height);
        media::want(&attachment);
        let album = album.clone().filter(|_| !item.is_video());
        let (attachment, reply_to) = (Some(attachment), reply_to.take());
        post(&conversation, Message { attachment, reply_to, album, once, silent, ..draft });
    }
    // Still an answer, if nothing before them could be sent.
    super::send_text(&conversation, &words, reply_to, silent);
    all
}
