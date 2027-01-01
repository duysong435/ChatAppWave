//! Notifications off for a while, or until turned on again: of one
//! conversation or all. The server keeps it, so it holds on every device.

use std::time::Duration;

use chrono::DateTime;
use nsh_base::alert_dialog;
use nsh_core::{prelude::*, time::unix_ms};

use crate::{
    chat, session,
    supabase::{ApiError, db},
    ui,
};

/// Whether all notifications are off, and until when (`None`: until turned on).
#[derive(Clone, Debug, Default, PartialEq)]
struct Quiet(Option<Option<String>>);

fn state() -> Signal<Quiet> {
    global::<Quiet>()
}

pub(crate) fn reset() {
    state().set(Quiet::default());
}

/// How long all notifications are off; nothing while they are on.
pub(crate) fn all() -> Option<Option<String>> {
    state().get().0
}

pub(crate) async fn refresh() -> Result<(), ApiError> {
    let quiet = db::my_quiet(&session::token().await?).await?;
    if session::signed_in() {
        state().set(Quiet(quiet));
    }
    Ok(())
}

/// Turns off the notifications of a conversation, or all, for these minutes;
/// `None`: until turned on, 0: turns them on.
pub(crate) async fn set(conversation: Option<&str>, minutes: Option<u32>) -> Result<(), ApiError> {
    db::mute_for(&session::token().await?, conversation, minutes).await?;
    match conversation {
        Some(_) => chat::refresh_conversations().await,
        None => refresh().await,
    }
}

/// Asks for how long. `None`: the user changed their mind.
pub(crate) async fn ask() -> Option<Option<u32>> {
    let answer = alert_dialog()
        .title(tr!("Tắt thông báo"))
        .action_sheet()
        .action("10", tr!("10 phút"))
        .action("30", tr!("30 phút"))
        .action("60", tr!("1 giờ"))
        .action("ever", tr!("Đến khi tôi bật lại"))
        .cancel("cancel", tr!("Hủy"))
        .show()
        .await
        .ok()?;
    match answer.action.as_deref()? {
        "ever" => Some(None),
        minutes => minutes.parse().ok().map(Some),
    }
}

pub(crate) fn label(until: Option<&str>) -> String {
    match until {
        Some(until) => tr!("Đang tắt đến {0}", ui::hour(until)),
        None => tr!("Đang tắt").to_owned(),
    }
}

/// Fetches again when the next of them ends, so that the app shows it.
pub(crate) fn follow() {
    let next = computed(|| {
        let ends = chat::mutes_end().into_iter().chain(all().flatten());
        ends.filter_map(|at| DateTime::parse_from_rfc3339(&at).ok()).map(|at| at.timestamp_millis()).min()
    });
    effect(move || {
        let Some(at) = next.get() else {
            return;
        };
        spawn(async move {
            let left = (at as f64 - unix_ms()).max(0.0);
            timer(Duration::from_secs_f64(left / 1000.0 + 1.0)).await;
            // Again while the server's clock is behind, or out of reach.
            loop {
                let _ = refresh().await;
                let _ = chat::refresh_conversations().await;
                timer(Duration::from_secs(15)).await;
            }
        });
    });
}
