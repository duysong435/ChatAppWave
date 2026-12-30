//! Words in another style, and covered ones.

use super::*;

const MARKED: &str = r#"[{"id":"m1","seq":1,"conversation_id":"c1","sender_id":"u2","body":"Đến *ngay* nhé: ||bí mật||","created_at":"2026-12-28T10:00:00+00:00"}]"#;

#[test]
fn marks_are_not_shown_and_covered_words_wait_for_a_tap() -> Result<(), String> {
    let list = CONVERSATIONS.replace("Chào bạn", "Đến *ngay* nhé: ▒▒▒▒▒");
    let mut app = start(true, &[
        ("POST /rest/v1/rpc/list_conversations", 200, list.as_str()),
        FRIENDS,
        READ,
        ("GET /rest/v1/messages*", 200, MARKED),
    ]);
    app.wait_for("text:Đến ngay nhé: ▒▒▒▒▒")?;
    app.press("text:Lan")?;
    app.wait_for("text:Đến ngay nhé: ▒▒ ▒▒▒")?;
    app.press("▒▒ ▒▒▒")?;
    app.wait_for("text:Đến ngay nhé: bí mật")
}

#[test]
fn selected_words_get_a_mark() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, READ, HISTORY]);
    open_lan(&mut app)?;
    app.type_text("text:Nhắn tin", "gấp lắm")?;
    assert!(app.press("role:button[Đậm]").is_err(), "nothing is selected");
    app.press_key("Ctrl+A")?;
    app.press("role:button[Đậm]")?;
    app.press("role:button[Gửi]")?;
    app.wait_for("text:gấp lắm")
}
