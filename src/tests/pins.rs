//! Several pinned messages.

use super::*;

const PINNED: (&str, u16, &str) = ("POST /rest/v1/rpc/pinned", 200, r#"[{"id":"m2","seq":2,"conversation_id":"c1","sender_id":"u2","sender_name":"Lan","body":"Họp lúc 9 giờ","created_at":"2026-12-28T10:01:00+00:00"},{"id":"m1","seq":1,"conversation_id":"c1","sender_id":"u2","sender_name":"Lan","body":"Mật khẩu wifi","created_at":"2026-12-28T10:00:00+00:00"}]"#);

fn open(more: &[(&str, u16, &str)]) -> Result<Headless, String> {
    let list = CONVERSATIONS.replacen(r#""last_body":"#, r#""pinned_id":"m2","last_body":"#, 1);
    let rows = history(&[
        message("m2", 2, "u2", "Họp lúc 9 giờ", &in_seconds(-60), ""),
        message("m1", 1, "u2", "Mật khẩu wifi", &in_seconds(-90), ""),
    ]);
    let mut routes = vec![("POST /rest/v1/rpc/list_conversations", 200, list.as_str()), FRIENDS, READ, PINNED, ("GET /rest/v1/messages*", 200, rows.as_str())];
    routes.extend_from_slice(more);
    let mut app = start(true, &routes);
    app.wait_for("Lan")?;
    app.press("Lan")?;
    app.wait_for("text:Lan: Họp lúc 9 giờ")?;
    Ok(app)
}

#[test]
fn every_pinned_message_is_reached() -> Result<(), String> {
    let mut app = open(&[])?;
    app.wait_for("role:button[Xem 2 tin]")?;
    // One after the other in the bar.
    app.press("text:Lan: Họp lúc 9 giờ")?;
    app.wait_for("text:Lan: Mật khẩu wifi")?;
    app.press("text:Lan: Mật khẩu wifi")?;
    app.wait_for("text:Lan: Họp lúc 9 giờ")?;
    app.press("role:button[Xem 2 tin]")?;
    app.wait_for("text:Tin đã ghim")?;
    app.wait_for("Mật khẩu wifi")
}

#[test]
fn one_that_is_not_on_top_can_be_unpinned() -> Result<(), String> {
    let mut app = open(&[("POST /rest/v1/rpc/pin_message", 400, r#"{"code":"CW033","message":"too many pinned"}"#)])?;
    app.wait_for("role:button[Xem 2 tin]")?;
    app.long_press("text:Mật khẩu wifi")?;
    app.press("role:button[Bỏ ghim]")?;
    app.wait_for("text:Mỗi cuộc trò chuyện có tối đa 50 tin ghim. Bỏ ghim bớt rồi thử lại.")
}
