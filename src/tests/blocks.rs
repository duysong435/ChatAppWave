//! Blocking somebody from the privacy page, and what a chat with them shows.

use super::{
    strangers::{against, sent},
    *,
};

const RULES: (&str, u16, &str) = ("POST /rest/v1/rpc/my_stranger_rules", 200, r#"{"messages":true,"calls":false}"#);
const BLOCKED: (&str, u16, &str) = ("POST /rest/v1/rpc/set_blocked", 204, "");
const LAN_BLOCKED: (&str, u16, &str) = (
    "POST /rest/v1/rpc/list_people",
    200,
    r#"[{"id":"u2","username":"lan","display_name":"Lan","state":"blocked"}]"#,
);
const ROW: &str = "role:button[Chặn một người]";

fn open_privacy(app: &mut Headless) -> Result<(), String> {
    open_tab(app, ACCOUNT)?;
    app.press("role:button[Quyền riêng tư]")?;
    app.wait_for(ROW)
}

#[test]
fn a_friend_is_blocked_from_the_privacy_page() -> Result<(), String> {
    let (mut app, network) = against(&[LIST, FRIENDS, ME, SHOWN, RULES, BLOCKED]);
    open_privacy(&mut app)?;
    app.wait_for("text:Bạn chưa chặn ai")?;
    app.press(ROW)?;
    app.wait_for("text:Lời mời kết bạn")?;
    // Minh, who asked to be a friend, comes before Lan, who is one.
    choose(&mut app, "Chặn");
    app.press("role:button[Chặn] >> nth=1")?;
    app.wait_for_gone("text:Lời mời kết bạn", SOON)?;
    app.wait_for(ROW)?;
    assert_eq!(sent(&network, "set_blocked"), [serde_json::json!({ "p_user_id": "u2", "p_blocked": true })]);
    Ok(())
}

#[test]
fn nobody_is_blocked_without_a_yes() -> Result<(), String> {
    let (mut app, network) = against(&[LIST, FRIENDS, ME, SHOWN, RULES, BLOCKED]);
    open_privacy(&mut app)?;
    app.press(ROW)?;
    app.wait_for("text:Bạn bè")?;
    choose(&mut app, "Hủy");
    app.press("role:button[Chặn] >> nth=1")?;
    app.wait_for("text:Lời mời kết bạn")?;
    assert!(sent(&network, "set_blocked").is_empty());
    Ok(())
}

#[test]
fn somebody_a_search_finds_is_blocked_and_a_refusal_is_told() -> Result<(), String> {
    let found = r#"[{"id":"u9","username":"hoa","display_name":"Hoa"}]"#;
    let (mut app, network) = against(&[
        LIST,
        FRIENDS,
        SHOWN,
        RULES,
        ("GET /rest/v1/profiles*", 200, found),
        ("POST /rest/v1/rpc/set_blocked", 400, r#"{"code":"CW005"}"#),
    ]);
    open_privacy(&mut app)?;
    app.press(ROW)?;
    app.type_text("text:Tên người dùng hoặc số điện thoại", "hoa")?;
    app.wait_for("@hoa")?;
    choose(&mut app, "Chặn");
    app.press("role:button[Chặn]")?;
    app.wait_for("Không tìm thấy, hoặc bạn không còn quyền.")?;
    assert_eq!(sent(&network, "set_blocked"), [serde_json::json!({ "p_user_id": "u9", "p_blocked": true })]);
    Ok(())
}

#[test]
fn the_privacy_page_lists_the_blocked_and_unblocks_them() -> Result<(), String> {
    let (mut app, network) = against(&[LIST, LAN_BLOCKED, ME, SHOWN, RULES, BLOCKED]);
    open_privacy(&mut app)?;
    app.wait_for("text:Đang chặn 1 người")?;
    app.wait_for("text:Đã chặn")?;
    app.wait_for("@lan")?;
    app.press("role:button[Bỏ chặn]")?;
    app.wait_for("text:Đang chặn 1 người")?;
    assert_eq!(sent(&network, "set_blocked"), [serde_json::json!({ "p_user_id": "u2", "p_blocked": false })]);
    Ok(())
}

#[test]
fn a_chat_with_somebody_blocked_offers_to_unblock_them() -> Result<(), String> {
    let (mut app, network) = against(&[LIST, LAN_BLOCKED, READ, HISTORY, BLOCKED]);
    open_lan(&mut app)?;
    app.wait_for("Bạn đã chặn người này. Hai bạn không nhắn tin hay gọi cho nhau được.")?;
    assert!(app.shows("Khỏe không?"), "what was said stays");
    assert!(app.screen().count("text:Nhắn tin")? == 0, "nothing can be written");
    assert!(app.screen().count("role:button[Gọi thoại]")? == 0);
    app.press("role:button[Bỏ chặn]")?;
    assert_eq!(sent(&network, "set_blocked"), [serde_json::json!({ "p_user_id": "u2", "p_blocked": false })]);
    Ok(())
}
