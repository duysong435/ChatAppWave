//! Choosing the sounds of messages and calls.

use super::*;
use crate::sounds::{LENGTH, SILENCED};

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

/// Opens the page of sounds for all conversations.
fn open_sounds(app: &mut Headless) -> Result<(), String> {
    open_tab(app, ACCOUNT)?;
    app.press("role:button[Âm thanh]")
}

/// Opens those of the chat with Lan.
fn open_sounds_of_lan(app: &mut Headless) -> Result<(), String> {
    open_lan(app)?;
    app.press("role:button[Chi tiết]")?;
    app.press("role:button[Âm thanh: Theo cài đặt chung]")
}

const ROUTES: [(&str, u16, &str); 6] = [LIST, FRIENDS, ME, EMAIL, HISTORY, READ];

fn sounds_kept(folder: &Folder) -> usize {
    std::fs::read_dir(folder.0.join("sounds")).map_or(0, Iterator::count)
}

#[test]
fn a_file_of_the_users_is_a_sound_until_another_is_chosen() -> Result<(), String> {
    let (storage, folder) = (signed_in(), Folder::new());
    let mut app = launch_with(storage.clone(), &ROUTES, Some(&folder));
    open_sounds(&mut app)?;
    app.press("role:button[Chọn file nhạc cho cuộc gọi]")?;
    app.wait_for("role:radio[Hạ trắng] >> Đang chọn")?;
    assert_eq!(sounds_kept(&folder), 1);
    drop(app);

    // It is still there after a restart.
    let mut app = launch_with(storage.clone(), &ROUTES, Some(&folder));
    open_tab(&mut app, ACCOUNT)?;
    app.wait_for("text:Tin nhắn: Sóng · Cuộc gọi: Hạ trắng")?;
    app.press("role:button[Âm thanh]")?;
    app.press("role:radio[Bình minh]")?;
    app.wait_for("role:radio[Bình minh] >> Đang chọn")?;
    assert!(!app.shows("Hạ trắng"));
    assert_eq!(sounds_kept(&folder), 0);
    assert!(!storage.entries().contains_key("sound:others"));
    Ok(())
}

#[test]
fn a_file_that_is_no_sound_for_it_is_refused() -> Result<(), String> {
    for (length, button, said) in [
        ("0", "role:button[Chọn file nhạc cho cuộc gọi]", "text:Máy không phát được file này. Hãy chọn file nhạc khác."),
        ("240000", "role:button[Chọn file nhạc cho tin nhắn]", "text:Âm báo tin nhắn dài tối đa 30 giây. Hãy chọn file ngắn hơn."),
    ] {
        let folder = Folder::new();
        let device = [("session", SESSION), (LENGTH, length)].map(|(key, value)| (key.to_owned(), value.to_owned()));
        let mut app = launch_with(MemoryStorage::new(device), &ROUTES, Some(&folder));
        open_sounds(&mut app)?;
        app.press(button)?;
        app.wait_for(said)?;
        assert_eq!(app.screen().count("role:radio[Hạ trắng]")?, 0);
        assert_eq!(sounds_kept(&folder), 0);
    }
    Ok(())
}

#[test]
fn a_long_song_rings_for_calls() -> Result<(), String> {
    let folder = Folder::new();
    let device = [("session", SESSION), (LENGTH, "240000")].map(|(key, value)| (key.to_owned(), value.to_owned()));
    let mut app = launch_with(MemoryStorage::new(device), &ROUTES, Some(&folder));
    open_sounds(&mut app)?;
    app.press("role:button[Chọn file nhạc cho cuộc gọi]")?;
    app.wait_for("role:radio[Hạ trắng] >> Đang chọn")
}

#[test]
fn another_ringtone_of_the_phone_is_chosen_or_refused() -> Result<(), String> {
    let mut app = launch(signed_in(), &ROUTES);
    open_sounds(&mut app)?;
    app.press("role:button[Chọn nhạc chuông khác của máy]")?;
    app.wait_for("role:radio[Argon] >> Đang chọn")?;
    // The phone of the tests lets no message have it.
    app.press("role:button[Chọn âm báo khác của máy]")?;
    app.wait_for("text:Máy không cho dùng âm này. Hãy chọn âm khác.")?;
    assert_eq!(app.screen().count("role:radio[Argon]")?, 1);
    app.back()?;
    app.wait_for("text:Tin nhắn: Sóng · Cuộc gọi: Argon")
}

#[test]
fn a_conversation_has_sounds_of_its_own_until_signing_out() -> Result<(), String> {
    let storage = signed_in();
    let mut app = launch(storage.clone(), &ROUTES);
    open_sounds_of_lan(&mut app)?;
    app.wait_for("role:radio[Theo cài đặt chung (Sóng)] >> Đang chọn")?;
    app.press("role:radio[Giọt nước]")?;
    app.wait_for("role:radio[Giọt nước] >> Đang chọn")?;
    // Calls stay as they are, and so do the others' messages.
    assert_eq!(storage.entries()["chat:sounds"], r#"{"c1":["drop",null]}"#);
    assert!(!storage.entries().contains_key("sound:messages"));
    drop(app);

    let mut app = launch(storage.clone(), &ROUTES);
    open_lan(&mut app)?;
    app.press("role:button[Chi tiết]")?;
    app.wait_for("role:button[Âm thanh: Riêng]")?;
    drop(app);

    let mut app = launch(storage.clone(), &ROUTES);
    open_tab(&mut app, ACCOUNT)?;
    app.wait_for("text:Tin nhắn: Sóng · Cuộc gọi: Sóng")?;
    choose(&mut app, "Đăng xuất");
    app.press("role:button[Đăng xuất]")?;
    app.wait_for("role:button[Đăng nhập]")?;
    assert!(!storage.entries().contains_key("chat:sounds"));
    Ok(())
}

#[test]
fn a_conversation_goes_back_to_the_sounds_of_all() -> Result<(), String> {
    let storage = signed_in();
    let mut app = launch(storage.clone(), &ROUTES);
    open_sounds_of_lan(&mut app)?;
    app.press("role:radio[Chuông cổ điển]")?;
    app.wait_for("role:radio[Chuông cổ điển] >> Đang chọn")?;
    app.press("role:radio[Theo cài đặt chung (Sóng)] >> nth=1")?;
    app.wait_for("role:radio[Theo cài đặt chung (Sóng)] >> nth=1 >> Đang chọn")?;
    assert!(!storage.entries().contains_key("chat:sounds"));
    Ok(())
}
