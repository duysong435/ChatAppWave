//! Quick messages.

use super::{
    strangers::{against, sent},
    *,
};

const KEPT: (&str, u16, &str) = ("POST /rest/v1/rpc/my_quick_messages", 200, r#"[{"name":"dc","body":"12 Lê Lợi, Quận 1"},{"name":"stk","body":"0123456789 VCB"}]"#);

#[test]
fn a_slash_offers_what_is_kept_ready() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, READ, HISTORY, KEPT]);
    open_lan(&mut app)?;
    app.type_text("text:Nhắn tin", "/")?;
    app.wait_for("role:button[/dc]")?;
    app.press("role:button[/stk]")?;
    app.wait_for_gone("role:button[/dc]", SOON)?;
    app.press("role:button[Gửi]")?;
    app.wait_for("text:0123456789 VCB")
}

#[test]
fn a_quick_message_is_made_and_deleted() -> Result<(), String> {
    let (mut app, network) = against(&[
        LIST, FRIENDS, KEPT,
        ("POST /rest/v1/rpc/save_quick_message", 204, ""),
        ("POST /rest/v1/rpc/delete_quick_message", 204, ""),
    ]);
    app.wait_for("Lan")?;
    open_tab(&mut app, ACCOUNT)?;
    app.press("Tin nhắn nhanh")?;
    app.wait_for("role:button[/dc]")?;
    app.press("role:button[Tạo tin nhắn nhanh]")?;
    // A name is one word; one that is there is not replaced unasked.
    app.type_text("text:Tên viết liền, như stk", "D C")?;
    app.type_text("text:Nội dung", "Chào bạn")?;
    app.wait_for("text:Bạn đã có tin nhắn nhanh tên này.")?;
    assert!(app.press("role:button[Lưu]").is_err());
    app.type_text("text:D C", "hi")?;
    app.press("role:button[Lưu]")?;
    app.wait_until("it is saved", SOON, |_| !sent(&network, "save_quick_message").is_empty())?;
    let saved = &sent(&network, "save_quick_message")[0];
    assert_eq!((&saved["p_body"], &saved["p_was"]), (&"Chào bạn".into(), &serde_json::Value::Null));
    app.press("role:button[/dc]")?;
    choose(&mut app, "Xóa");
    app.press("role:button[Xóa tin nhắn nhanh]")?;
    app.wait_until("it is deleted", SOON, |_| !sent(&network, "delete_quick_message").is_empty())
}
