//! Chats behind a PIN.

use super::{strangers::{against, sent}, *};

const NONE: (&str, u16, &str) = ("POST /rest/v1/rpc/my_marks", 200, r#"{"labels":[],"unread":[],"hidden":{"pin":false,"chats":[]},"stars":[]}"#);
const LAN: (&str, u16, &str) = ("POST /rest/v1/rpc/my_marks", 200, r#"{"labels":[],"unread":[],"hidden":{"pin":true,"chats":["c1"]},"stars":[]}"#);
const HIDDEN: (&str, u16, &str) = ("POST /rest/v1/rpc/hide_chat", 204, "");

fn enter(app: &mut Headless, pin: &str) -> Result<(), String> {
    for digit in pin.chars() {
        app.press(&format!("role:button[{digit}]"))?;
    }
    app.settle();
    Ok(())
}

fn open_hidden(app: &mut Headless) -> Result<(), String> {
    open_tab(app, ACCOUNT)?;
    app.press("role:button[Trò chuyện ẩn]")?;
    app.wait_for("text:Nhập mã PIN")
}

#[test]
fn the_first_hidden_chat_takes_a_new_pin() -> Result<(), String> {
    let (mut app, network) = against(&[LIST, FRIENDS, NONE, HIDDEN, ("POST /rest/v1/rpc/set_hidden_pin", 204, ""), ("POST /rest/v1/rpc/open_hidden", 200, "true")]);
    app.wait_for("text:Lan")?;
    choose(&mut app, "Ẩn trò chuyện");
    app.long_press("text:Lan")?;
    app.wait_for("text:Đặt mã PIN cho trò chuyện ẩn")?;
    enter(&mut app, "123456")?;
    app.wait_for("text:Nhập lại mã PIN mới")?;
    enter(&mut app, "123455")?;
    app.wait_for("text:Hai mã PIN không giống nhau.")?;
    enter(&mut app, "123456")?;
    app.wait_for("text:Nhóm Hè")?;
    assert!(!app.shows("Lan"), "it is hidden");
    assert_eq!(sent(&network, "set_hidden_pin"), [serde_json::json!({ "p_pin": "123456" })]);
    assert_eq!(sent(&network, "hide_chat"), [serde_json::json!({ "p_conversation_id": "c1", "p_hidden": true })]);
    Ok(())
}

#[test]
fn a_hidden_chat_shows_after_the_pin_only() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, LAN, READ, HISTORY, ("POST /rest/v1/rpc/open_hidden", 200, "true")]);
    app.wait_for("text:Nhóm Hè")?;
    app.settle();
    assert!(!app.shows("Lan"));
    open_hidden(&mut app)?;
    enter(&mut app, "123456")?;
    app.wait_for("text:Lan")?;
    assert!(!app.shows("Nhập mã PIN"));
    app.press("text:Lan")?;
    app.wait_for("Khỏe không?")
}

#[test]
fn a_wrong_pin_opens_nothing() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, LAN, ("POST /rest/v1/rpc/open_hidden", 200, "false")]);
    open_hidden(&mut app)?;
    enter(&mut app, "111111")?;
    app.wait_for("text:Mã PIN không đúng.")?;
    assert!(!app.shows("Lan"));
    Ok(())
}

#[test]
fn too_many_wrong_pins_are_told() -> Result<(), String> {
    let refused = r#"{"code":"CW029","message":"too many wrong PINs"}"#;
    let mut app = start(true, &[LIST, FRIENDS, LAN, ("POST /rest/v1/rpc/open_hidden", 400, refused)]);
    open_hidden(&mut app)?;
    enter(&mut app, "111111")?;
    app.wait_for("text:Bạn đã nhập sai quá nhiều lần. Thử lại sau 10 phút.")
}

#[test]
fn a_friend_leads_to_their_hidden_chat_through_the_pin() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, LAN, READ, HISTORY, ("POST /rest/v1/rpc/start_direct_chat", 200, r#""c1""#), ("POST /rest/v1/rpc/open_hidden", 200, "true")]);
    open_tab(&mut app, FRIENDS_TAB)?;
    app.press("role:button[Nhắn tin]")?;
    app.wait_for("text:Nhập mã PIN")?;
    assert!(!app.shows("Khỏe không?"));
    enter(&mut app, "123456")?;
    app.wait_for("Khỏe không?")
}

#[test]
fn a_forgotten_pin_is_replaced_with_the_password() -> Result<(), String> {
    let (mut app, network) = against(&[
        LIST, FRIENDS, LAN, EMAIL, LOGOUT, CONFIRMED,
        ("POST /rest/v1/rpc/set_hidden_pin", 204, ""),
        ("POST /rest/v1/rpc/open_hidden", 200, "true"),
    ]);
    open_hidden(&mut app)?;
    app.press("role:button[Quên mã PIN?]")?;
    app.type_text("text:Mật khẩu đăng nhập", "matkhau123")?;
    app.press("role:button[Tiếp tục]")?;
    app.wait_for("text:Đặt mã PIN cho trò chuyện ẩn")?;
    enter(&mut app, "654321")?;
    app.wait_for("text:Nhập lại mã PIN mới")?;
    enter(&mut app, "654321")?;
    app.wait_for("text:Lan")?;
    assert_eq!(sent(&network, "set_hidden_pin"), [serde_json::json!({ "p_pin": "654321" })]);
    Ok(())
}
