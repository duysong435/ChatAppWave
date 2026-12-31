//! A conversation in a bubble: a second copy of the app, over the same storage.

use std::sync::Mutex;

use nsh_core::prelude::{IntoElement, ParentElement, Styled, component, view};

use super::*;
use crate::chat_head::{ENDED, HIDDEN, OPENED, OPENED_APP, REFUSES, SETTING, SETTINGS_OPENED};

/// What the bubble of Lan's conversation holds.
#[component]
fn InBubble() -> impl IntoElement {
    view().flex_1().child(crate::copy(Some("c1".to_owned())))
}

/// That of the group: one test's alone, as the bubbles that run are those of
/// the process.
#[component]
fn GroupInBubble() -> impl IntoElement {
    view().flex_1().child(crate::copy(Some("g1".to_owned())))
}

fn network(routes: &[(&str, u16, &str)]) -> Arc<StubNetwork> {
    Arc::new(StubNetwork::new(routes.iter().map(|(route, status, body)| on_server(route, answer(*status, body)))))
}

fn bubble(storage: Arc<MemoryStorage>, network: Arc<StubNetwork>) -> Headless {
    bubble_of(Root::of::<InBubble>(), storage, network)
}

fn bubble_of(root: Root, storage: Arc<MemoryStorage>, network: Arc<StubNetwork>) -> Headless {
    let mut config = EngineConfig { network: Some(network), storage: Some(storage), ..EngineConfig::new(root) };
    config.environment.os = Os::Android;
    Headless::start(config).unwrap()
}

/// Waits for what another copy of the app, or a task, does to the storage.
fn wait_until(app: &mut Headless, what: impl Fn() -> bool) -> Result<(), String> {
    for _ in 0..100 {
        if what() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
        let _ = app.screen();
    }
    Err("it did not happen".to_owned())
}

const STORED: &str = r#"{"id":"m2","seq":2,"conversation_id":"c1","sender_id":"me","body":"Mình khỏe","created_at":"2026-12-28T10:01:00+00:00"}"#;
const SENT: (&str, u16, &str) = ("POST /rest/v1/rpc/send_message", 200, STORED);

#[test]
fn a_bubble_shows_its_conversation_and_sends_there() -> Result<(), String> {
    let storage = signed_in();
    let mut app = bubble(storage.clone(), network(&[LIST, FRIENDS, READ, HISTORY, SENT]));
    app.wait_for("Khỏe không?")?;
    for hidden in ["Tạo nhóm", "Quay lại", "Gọi thoại", "Gọi video"] {
        assert!(!app.shows(hidden), "{hidden}");
    }
    app.type_text("text:Nhắn tin", "Mình khỏe")?;
    app.press("role:button[Gửi]")?;
    app.wait_for("Mình khỏe")?;
    // Its pages go back to it.
    app.press("role:button[Chi tiết]")?;
    app.wait_for("Hình nền")?;
    app.back()?;
    app.wait_for_gone("Hình nền", SOON)?;
    app.press("role:button[Mở trong Wave]")?;
    wait_until(&mut app, || storage.entries().get(OPENED_APP).is_some_and(|id| id == "c1"))
}

#[test]
fn the_app_sends_what_a_closed_bubble_could_not() -> Result<(), String> {
    // The app starts later, or is open when the bubble closes.
    for open in [false, true] {
        takes_over(open)?;
    }
    Ok(())
}

fn takes_over(open: bool) -> Result<(), String> {
    let storage = signed_in();
    let fails = network(&[LIST, FRIENDS, READ, HISTORY, IN_GROUP, ("POST /rest/v1/rpc/send_message", 503, "{}")]);
    let mut head = bubble_of(Root::of::<GroupInBubble>(), storage.clone(), fails);
    head.wait_for("Khỏe không?")?;
    head.type_text("text:Nhắn tin", "Mình khỏe")?;
    head.press("role:button[Gửi]")?;
    wait_until(&mut head, || storage.entries().contains_key("chat:unsent:g1"))?;
    let mut head = Some(head);
    if !open {
        head = None;
    }
    let stored = STORED.replace("c1", "g1");
    let sent = ("POST /rest/v1/rpc/send_message", 200, stored.as_str());
    let works = network(&[LIST, FRIENDS, READ, HISTORY, IN_GROUP, sent]);
    let mut app = launch_against(Os::Android, storage.clone(), works.clone(), None);
    app.press("Nhóm Hè")?;
    if open {
        app.wait_for("Khỏe không?")?;
        assert!(storage.entries().contains_key("chat:unsent:g1"));
        drop(head);
    }
    app.wait_for("Mình khỏe")?;
    wait_until(&mut app, || works.requests().iter().any(|request| request.url.ends_with("/send_message")))?;
    assert!(!storage.entries().contains_key("chat:unsent:g1"));
    Ok(())
}

#[test]
fn a_bubble_goes_when_the_user_signs_out_in_the_app() -> Result<(), String> {
    let storage = signed_in();
    let mut head = bubble(storage.clone(), network(&[LIST, FRIENDS, READ, HISTORY]));
    head.wait_for("Khỏe không?")?;
    let mut app = launch(storage.clone(), &[LIST, FRIENDS, ("POST /auth/v1/logout*", 204, "")]);
    open_tab(&mut app, ACCOUNT)?;
    choose(&mut app, "Đăng xuất");
    app.press("role:button[Đăng xuất]")?;
    wait_until(&mut head, || storage.entries().contains_key(ENDED))?;
    head.wait_for("Mở Wave để đăng nhập.")?;
    // Nothing of the account is written again.
    assert!(!storage.entries().keys().any(|key| key.starts_with("chat:") || key == "session"));
    Ok(())
}

#[test]
fn a_bubble_goes_with_its_conversation() -> Result<(), String> {
    let storage = signed_in();
    let mut app = bubble(storage.clone(), network(&[("POST /rest/v1/rpc/list_conversations", 200, "[]"), FRIENDS, HISTORY]));
    wait_until(&mut app, || storage.entries().contains_key(ENDED))
}

#[test]
fn a_draft_goes_from_the_bubble_to_the_app() -> Result<(), String> {
    let storage = signed_in();
    let mut app = launch(storage.clone(), &[LIST, FRIENDS, READ, HISTORY]);
    let mut head = bubble(storage.clone(), network(&[LIST, FRIENDS, READ, HISTORY]));
    head.wait_for("Khỏe không?")?;
    head.type_text("text:Nhắn tin", "Mai gặp")?;
    wait_until(&mut head, || storage.entries().get("chat:drafts").is_some_and(|drafts| drafts.contains("Mai gặp")))?;
    app.press("Lan")?;
    app.wait_for("Mai gặp")
}

#[test]
fn only_one_copy_of_the_app_refreshes_the_session() -> Result<(), String> {
    let old = SESSION.replace("9e15", "1");
    let storage = MemoryStorage::new([("session".to_owned(), old)]);
    let token = r#"{"access_token":"t2","refresh_token":"r2","expires_in":3600,"user":{"id":"me"}}"#;
    let network = network(&[("POST /auth/v1/token?grant_type=refresh_token", 200, token), LIST, FRIENDS, READ, HISTORY]);
    let mut head = bubble(storage.clone(), network.clone());
    let mut app = launch_against(Os::Android, storage.clone(), network.clone(), None);
    head.wait_for("Khỏe không?")?;
    app.wait_for("Chào bạn")?;
    let refreshed = network.requests().iter().filter(|request| request.url.contains("grant_type=refresh_token")).count();
    assert_eq!(refreshed, 1);
    Ok(())
}

#[test]
fn the_settings_lead_to_the_bubbles_where_the_phone_has_them() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS]);
    open_tab(&mut app, ACCOUNT)?;
    app.wait_for("role:button[Khóa ứng dụng]")?;
    assert!(!app.shows("Bong bóng chat"));
    let storage = signed_in();
    let mut entries = storage.entries();
    entries.insert(SETTING.to_owned(), "1".to_owned());
    let mut app = launch(MemoryStorage::new(entries), &[LIST, FRIENDS]);
    open_tab(&mut app, ACCOUNT)?;
    app.wait_for("Cuộc trò chuyện bạn chọn")
}

/// A phone that has bubbles, and whatever else is set.
fn with_bubbles(also: &[&str]) -> Arc<MemoryStorage> {
    let mut entries = signed_in().entries();
    entries.extend([SETTING].iter().chain(also).map(|key| ((*key).to_owned(), "1".to_owned())));
    MemoryStorage::new(entries)
}

#[test]
fn a_long_press_opens_the_bubble_of_a_chat() -> Result<(), String> {
    for (name, id) in [("text:Nhóm Hè", "g1"), ("text:Lan", "c1")] {
        let storage = with_bubbles(&[]);
        let mut app = launch(storage.clone(), &[LIST, FRIENDS]);
        app.wait_for(name)?;
        choose(&mut app, "Mở bong bóng chat");
        app.long_press(name)?;
        wait_until(&mut app, || storage.entries().get(OPENED).is_some_and(|opened| opened == id))?;
    }
    Ok(())
}

/// The labels of the dialogs that show from now on; each is answered with the
/// first of `answers` it has.
fn labels_of(app: &mut Headless, answers: &'static [&'static str]) -> Arc<Mutex<Vec<String>>> {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let kept = seen.clone();
    app.on_dialog(move |dialog| {
        let shown = format!("{dialog:?}");
        let answer = answers.iter().find(|answer| shown.contains(**answer)).unwrap_or(&"Hủy");
        kept.lock().unwrap().push(shown);
        DialogAnswer::Press((*answer).to_owned())
    });
    seen
}

#[test]
fn a_bubble_the_system_refuses_leads_to_its_settings() -> Result<(), String> {
    let storage = with_bubbles(&[REFUSES]);
    let mut app = launch(storage.clone(), &[LIST, FRIENDS]);
    app.wait_for("text:Nhóm Hè")?;
    let dialogs = labels_of(&mut app, &["Mở bong bóng chat", "Mở cài đặt"]);
    app.long_press("text:Nhóm Hè")?;
    wait_until(&mut app, || dialogs.lock().unwrap().len() == 2)?;
    assert!(dialogs.lock().unwrap()[1].contains("Android đang chặn bong bóng này"));
    wait_until(&mut app, || storage.entries().contains_key(SETTINGS_OPENED))?;
    assert!(!storage.entries().contains_key(OPENED));
    Ok(())
}

#[test]
fn no_bubble_is_offered_where_none_can_be() -> Result<(), String> {
    // A phone without them, and one whose notifications name nobody.
    for storage in [signed_in(), with_bubbles(&["push:hides"])] {
        let mut app = launch(storage, &[LIST, FRIENDS]);
        app.wait_for("text:Nhóm Hè")?;
        let dialogs = labels_of(&mut app, &[]);
        app.long_press("text:Nhóm Hè")?;
        wait_until(&mut app, || !dialogs.lock().unwrap().is_empty())?;
        let shown = dialogs.lock().unwrap()[0].clone();
        assert!(shown.contains("Gắn nhãn") && !shown.contains("bong bóng"), "{shown}");
    }
    Ok(())
}

/// What the server says of the user's chats: this one is behind the PIN.
const LAN_IS_HIDDEN: (&str, u16, &str) = ("POST /rest/v1/rpc/my_marks", 200, r#"{"labels":[],"unread":[],"hidden":{"pin":true,"chats":["c1"]},"stars":[]}"#);

#[test]
fn a_chat_that_is_hidden_takes_its_bubble_along() -> Result<(), String> {
    let storage = signed_in();
    let marks = r#"{"labels":[],"unread":[],"hidden":{"pin":true,"chats":[]},"stars":[]}"#;
    let routes = [LIST, FRIENDS, ("POST /rest/v1/rpc/my_marks", 200, marks), ("POST /rest/v1/rpc/hide_chat", 204, "")];
    let mut app = launch(storage.clone(), &routes);
    app.wait_for("text:Lan")?;
    choose(&mut app, "Ẩn trò chuyện");
    app.long_press("text:Lan")?;
    wait_until(&mut app, || storage.entries().get(HIDDEN).is_some_and(|id| id == "c1"))
}

#[test]
fn a_chat_hidden_on_another_device_goes_from_its_bubble() -> Result<(), String> {
    let storage = signed_in();
    let mut head = bubble(storage.clone(), network(&[LIST, FRIENDS, READ, HISTORY, LAN_IS_HIDDEN]));
    wait_until(&mut head, || storage.entries().contains_key(ENDED))?;
    assert_eq!(storage.entries().get(HIDDEN).map(String::as_str), Some("c1"));
    assert!(!head.shows("Khỏe không?"));
    // Nor does one that starts without a network.
    let mut head = bubble(storage, network(&[]));
    head.settle();
    assert!(!head.shows("Lan"));
    Ok(())
}

#[test]
fn back_closes_the_photo_tray_of_a_bubble() -> Result<(), String> {
    let mut head = bubble(signed_in(), network(&[LIST, FRIENDS, READ, HISTORY]));
    head.wait_for("Khỏe không?")?;
    head.press("role:button[Gửi ảnh, video hoặc file]")?;
    head.wait_for("role:button[Ảnh a02.jpg]")?;
    head.back()?;
    head.wait_for_gone("role:button[Ảnh a02.jpg]", SOON)?;
    head.wait_for("Khỏe không?")
}
