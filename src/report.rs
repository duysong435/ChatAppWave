//! Reporting a person, or a message of theirs, to who runs Wave.

use nsh_base::alert_dialog;
use nsh_core::prelude::*;

use crate::{
    people::{self, Change},
    session,
    supabase::{
        ApiError,
        db::{self, Relation},
        posts, stickers,
    },
    ui,
};

/// What the server calls a reason, and what the user reads.
const REASONS: [(&str, &str); 6] = [
    ("spam", "Spam, quảng cáo"),
    ("harassment", "Quấy rối, xúc phạm"),
    ("sexual", "Nội dung tình dục"),
    ("violence", "Bạo lực, đe dọa"),
    ("fraud", "Lừa đảo, giả mạo"),
    ("other", "Lý do khác"),
];

/// Asks why, reports `user` (for this message of theirs), and offers to block
/// them, unless they are.
pub(crate) async fn ask(user: &str, message: Option<&str>) -> Result<(), ApiError> {
    let title = if message.is_some() { tr!("Báo cáo tin nhắn này vì") } else { tr!("Báo cáo người này vì") };
    let Some(reason) = reason(title).await else {
        return Ok(());
    };
    db::report(&session::token().await?, user, message, reason).await?;
    reported(user).await
}

/// As [`ask`], for a post or a comment of `user`.
pub(crate) async fn ask_post(user: &str, id: &str, title: &'static str) -> Result<(), ApiError> {
    let Some(reason) = reason(title).await else {
        return Ok(());
    };
    posts::report(&session::token().await?, id, reason).await?;
    reported(user).await
}

/// As [`ask`], for a pack of stickers that `user` shared.
pub(crate) async fn ask_pack(user: &str, id: &str) -> Result<(), ApiError> {
    let Some(reason) = reason(tr!("Báo cáo bộ sticker này vì")).await else {
        return Ok(());
    };
    stickers::report(&session::token().await?, id, reason).await?;
    reported(user).await
}

/// `None`: the user changed their mind.
async fn reason(title: &'static str) -> Option<&'static str> {
    let mut sheet = alert_dialog().title(title).action_sheet();
    for (reason, label) in REASONS {
        sheet = sheet.action(reason, tr!(label));
    }
    let answer = sheet.cancel("cancel", tr!("Hủy")).show().await.ok()?.action?;
    REASONS.iter().map(|(reason, _)| *reason).find(|reason| answer == *reason)
}

/// Says that it is done, and offers to block them.
async fn reported(user: &str) -> Result<(), ApiError> {
    if untracked(|| people::relation(user)) == Some(Relation::Blocked) {
        let _ = alert_dialog().title(tr!("Đã gửi báo cáo.")).action("ok", tr!("Đóng")).show().await;
    } else if ui::confirm(tr!("Đã gửi báo cáo. Chặn luôn người này? Hai bạn sẽ không nhắn tin được."), tr!("Chặn")).await {
        people::change(user, Change::Block).await?;
    }
    Ok(())
}
