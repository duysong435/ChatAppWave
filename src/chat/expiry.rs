//! Messages that delete themselves: the server does it, and this device drops
//! its copies at the same time, also while it is offline.

use std::time::Duration;

use chrono::DateTime;
use nsh_core::{prelude::*, time::unix_ms};

use super::{cache, chats, save_thread};
use crate::media;

/// Asked again at least this often: the device may sleep meanwhile.
const LONGEST: f64 = 3_600_000.0;

/// When it is over, in milliseconds. A time that cannot be read is none.
pub(super) fn ends(at: Option<&str>) -> Option<i64> {
    DateTime::parse_from_rfc3339(at?).ok().map(|at| at.timestamp_millis())
}

pub(super) fn is_over(at: Option<&str>, now: f64) -> bool {
    ends(at).is_some_and(|at| at as f64 <= now)
}

pub(super) fn follow() {
    cache::drop_expired(unix_ms());
    let next = computed(|| {
        chats().with(|chats| {
            let messages = chats.threads.values().flat_map(|thread| &thread.messages);
            let quotes = chats.quotes.values().flatten();
            messages
                .map(|message| message.expires_at.as_deref())
                .chain(quotes.map(|quote| quote.expires_at.as_deref()))
                .filter_map(ends)
                .min()
        })
    });
    effect(move || {
        let Some(at) = next.get() else {
            return;
        };
        spawn(async move {
            loop {
                let left = at as f64 - unix_ms();
                if left <= 0.0 {
                    break;
                }
                timer(Duration::from_secs_f64(left.min(LONGEST) / 1000.0)).await;
            }
            drop_expired();
        });
    });
}

fn drop_expired() {
    let now = unix_ms();
    let mut changed = Vec::new();
    let mut gone = Vec::new();
    chats().update(|chats| {
        for (conversation, thread) in &mut chats.threads {
            let before = thread.messages.len();
            thread.messages.retain(|message| {
                let over = is_over(message.expires_at.as_deref(), now);
                if over {
                    gone.push(message.id.clone());
                }
                !over
            });
            if thread.messages.len() < before {
                changed.push(conversation.clone());
            }
        }
        for quote in chats.quotes.values_mut() {
            if quote.as_ref().is_some_and(|quote| is_over(quote.expires_at.as_deref(), now)) {
                *quote = None;
            }
        }
    });
    for id in gone {
        media::forget(&id);
    }
    for conversation in changed {
        save_thread(&conversation);
    }
}
