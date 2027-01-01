//! What the user takes out of the app: a conversation as a file of plain text, in
//! the device's downloads, and a picture among the device's own.

#[cfg_attr(target_os = "android", path = "export/android.rs")]
#[cfg_attr(not(target_os = "android"), path = "export/none.rs")]
mod system;

use chrono::{DateTime, Local};
use nsh_core::prelude::*;

pub(crate) use system::AVAILABLE;

use crate::{
    chat::{self, cards, rows},
    language,
    session,
    supabase::{
        ApiError,
        db::{Kind, LONG_PAGE, Row},
    },
};

/// The latest ones; all are in the memory at once.
const MOST: usize = 50_000;

/// Fetches the messages, telling `so_far` how many are here, and saves them.
/// The name of the file; `None`: this device did not take it.
pub(crate) async fn save(conversation: &str, so_far: Signal<usize>) -> Result<Option<String>, ApiError> {
    let title = untracked(|| chat::conversation(conversation)).map(|of| of.title).unwrap_or_default();
    let mut rows: Vec<Row> = Vec::new();
    let mut before = i64::MAX;
    loop {
        let page = rows::between(&session::token().await?, conversation, 0, before).await?;
        let (last, full) = (page.last().map(|row| row.seq), page.len() >= LONG_PAGE);
        rows.extend(page);
        let _ = so_far.try_set(rows.len());
        match last {
            Some(last) if full && rows.len() < MOST => before = last,
            _ => break,
        }
    }
    let now = Local::now();
    let mut text = tr!("Wave: {title}\nXuất lúc {0}, {1} tin\n\n", now.format(language::either("%H:%M %d/%m/%Y", "%-d %B %Y, %H:%M")), rows.len(), title);
    for row in rows.iter().rev() {
        text.push_str(&line(conversation, row));
        text.push('\n');
    }
    let name = file_name(&title, &now.format("%Y-%m-%d %H.%M").to_string());
    Ok(system::save(name.clone(), "text/plain", text.into_bytes()).await.then_some(name))
}

/// Puts a picture into the device's gallery. Whether it is there.
pub(crate) async fn picture(bytes: Vec<u8>) -> bool {
    let Ok(format) = image::guess_format(&bytes) else {
        return false;
    };
    let ending = format.extensions_str().first().copied().unwrap_or("jpg");
    let name = format!("Wave {}.{ending}", Local::now().format("%Y-%m-%d %H.%M.%S"));
    system::save(name, format.to_mime_type(), bytes).await
}

/// Puts a file somebody sent among the downloads, under its own name. Whether it
/// is there.
pub(crate) async fn file(name: &str, bytes: Vec<u8>) -> bool {
    system::save(plain(name, 200), "application/octet-stream", bytes).await
}

fn line(conversation: &str, row: &Row) -> String {
    let at = DateTime::parse_from_rfc3339(&row.created_at)
        .map(|at| at.with_timezone(&Local).format(language::either("%d/%m/%Y %H:%M", "%Y-%m-%d %H:%M")).to_string())
        .unwrap_or_default();
    let who = match untracked(|| chat::who(conversation, &row.sender_id)) {
        // They left the group, or their account is gone.
        name if name.is_empty() => tr!("Người dùng Wave").to_owned(),
        name => name,
    };
    if row.is_event {
        return format!("[{at}] {who} {}", language::event(&row.body));
    }
    let said = said(row);
    let edited = if row.edited_at.is_some() && row.deleted_at.is_none() { tr!(" (đã sửa)") } else { "" };
    format!("[{at}] {who}: {said}{edited}")
}

fn said(row: &Row) -> String {
    if row.deleted_at.is_some() {
        return tr!("(tin đã thu hồi)").to_owned();
    }
    let what = match &row.attachment {
        _ if row.sticker.is_some() => "[Sticker]".to_owned(),
        None => String::new(),
        Some(_) if row.once => tr!("[Ảnh xem một lần]").to_owned(),
        Some(file) if file.is_sticker() => "[Sticker]".to_owned(),
        Some(file) => match file.kind {
            Kind::Image => tr!("[Ảnh]").to_owned(),
            Kind::Voice => tr!("[Tin thoại]").to_owned(),
            Kind::File if file.is_round() => tr!("[Video tròn]").to_owned(),
            Kind::File if file.is_video() => "[Video]".to_owned(),
            Kind::File => format!("[File: {}]", file.name),
        },
    };
    let words = if row.poll.is_some() {
        tr!("[Bình chọn] {0}", row.body.replace('\n', " / "))
    } else if cards::of(&row.body).is_some() {
        // Its link is what is of use later.
        row.body.replace('\n', " ")
    } else {
        // As it was written: a file has no spoilers to hide.
        row.body.clone()
    };
    [what, words].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ")
}

/// What every system takes as a name.
fn file_name(title: &str, at: &str) -> String {
    format!("Wave {} {at}.txt", plain(title, 40).trim())
}

/// The last `most` letters of `name`, without what means something in a path.
fn plain(name: &str, most: usize) -> String {
    let skipped = name.chars().count().saturating_sub(most);
    name.chars().skip(skipped).map(|c| if c.is_control() || r#"\/:*?"<>|"#.contains(c) { ' ' } else { c }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_becomes_a_file_name() {
        assert_eq!(file_name("Lan/Minh: 2?", "2026-12-31 10.00"), "Wave Lan Minh  2 2026-12-31 10.00.txt");
    }
}
