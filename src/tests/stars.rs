//! Messages marked with a star.

use super::{strangers::{against, sent}, *};

const MINE: (&str, u16, &str) =
    ("POST /rest/v1/rpc/my_marks", 200, r#"{"labels":[],"unread":[],"hidden":{"pin":false,"chats":[]},"stars":["m1"]}"#);
const STARRED: (&str, u16, &str) = ("POST /rest/v1/rpc/my_starred", 200, r#"[{"id":"m1","seq":1,"conversation_id":"c1","sender_id":"u2","sender_name":"Lan","body":"Khỏe không?","created_at":"2026-12-28T10:00:00+00:00"}]"#);
const PAGE: &str = "role:button[Tin đánh dấu sao]";

#[test]
fn a_message_gets_a_star_and_loses_it() -> Result<(), String> {
    let (mut app, network) = against(&[LIST, FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/star_message", 204, "")]);
    open_lan(&mut app)?;
    app.long_press("Khỏe không?")?;
    app.press("role:button[Đánh dấu sao]")?;
    app.settle();
    app.long_press("Khỏe không?")?;
    app.press("role:button[Bỏ dấu sao]")?;
    app.settle();
    let on: Vec<_> = sent(&network, "star_message").into_iter().map(|body| body["p_on"].clone()).collect();
    assert_eq!(on, [true, false]);
    Ok(())
}

#[test]
fn starred_messages_are_listed_and_lead_back() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, READ, HISTORY, MINE, STARRED]);
    app.wait_for("text:Lan")?;
    open_tab(&mut app, ACCOUNT)?;
    app.press(PAGE)?;
    app.wait_for("text:Khỏe không?")?;
    app.press("text:Khỏe không?")?;
    app.wait_for("text:Nhắn tin")
}

#[test]
fn stars_that_cannot_be_fetched_are_explained() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, MINE, ("POST /rest/v1/rpc/my_starred", 400, REFUSED)]);
    app.wait_for("text:Lan")?;
    open_tab(&mut app, ACCOUNT)?;
    app.press(PAGE)?;
    app.wait_for(NOT_ALLOWED)?;
    app.wait_for("role:button[Thử lại]")
}
