//! Choosing the sounds of messages and calls.

use super::*;
use crate::sounds::SILENCED;

#[test]
fn the_sounds_are_chosen_apart_and_kept_across_a_restart() -> Result<(), String> {
    let storage = signed_in();
    let mut app = launch(storage.clone(), &[LIST, FRIENDS, ME, EMAIL]);
    open_tab(&mut app, ACCOUNT)?;
    app.wait_for("text:Tin nhắn: Sóng · Cuộc gọi: Sóng")?;
    app.press("role:button[Âm thanh]")?;
    app.press("role:radio[Giọt nước]")?;
    app.wait_for("role:radio[Giọt nước] >> Đang chọn")?;
    app.press("role:radio[Nhạc chuông của máy]")?;
    app.wait_for("role:radio[Nhạc chuông của máy] >> Đang chọn")?;
    app.wait_for("role:radio[Giọt nước] >> Đang chọn")?;
    assert_eq!(storage.entries()["sound:messages"], "drop");
    assert_eq!(storage.entries()["sound:ringing"], "system");
    drop(app);

    let mut app = launch(storage, &[LIST, FRIENDS, ME, EMAIL]);
    open_tab(&mut app, ACCOUNT)?;
    app.wait_for("text:Tin nhắn: Giọt nước · Cuộc gọi: Nhạc chuông của máy")
}

#[test]
fn a_silenced_phone_says_why_nothing_is_heard() -> Result<(), String> {
    let muted = "Máy đang tắt tiếng nên không nghe thử được.";
    let device = [("session", SESSION), (SILENCED, "1")].map(|(key, value)| (key.to_owned(), value.to_owned()));
    let mut app = launch(MemoryStorage::new(device), &[LIST, FRIENDS, ME, EMAIL]);
    open_tab(&mut app, ACCOUNT)?;
    app.press("role:button[Âm thanh]")?;
    app.press("role:radio[Bình minh]")?;
    app.wait_for(muted)
}
