//! Slow mode, and what a group says of its members.

use super::{
    strangers::{against, sent},
    *,
};

fn waits(screen: &nsh_testing::Screen) -> bool {
    screen.texts().iter().any(|text| text.starts_with("Chế độ chậm: gửi được sau"))
}

/// The group as an ordinary member sees it, with this slow mode.
fn slow_group(seconds: u32) -> String {
    format!(
        r#"[{{"is_owner":true,"group":{{"slow_seconds":{seconds}}},"profile":{{"id":"u2","username":"lan","display_name":"Lan"}},"tag":"Kế toán"}},{{"is_owner":false,"group":{{"slow_seconds":{seconds}}},"tag":null,"profile":{{"id":"me","username":"toi","display_name":"Tôi"}}}}]"#
    )
}

/// What Lan said, and what the user said this long ago.
fn said(seconds: i64) -> String {
    let at = (chrono::Utc::now() - chrono::TimeDelta::seconds(seconds)).to_rfc3339();
    let lan = MESSAGES.trim_matches(['[', ']']).replace("c1", "g1");
    format!(r#"[{{"id":"m2","seq":2,"conversation_id":"g1","sender_id":"me","body":"Rồi","created_at":"{at}"}},{lan}]"#)
}

#[test]
fn a_member_waits_in_slow_mode() -> Result<(), String> {
    let (list, people, rows) = (as_member(r#""members_write":true"#), slow_group(60), said(5));
    let (mut app, network) = against(&[
        ("POST /rest/v1/rpc/list_conversations", 200, &list), FRIENDS, READ,
        ("GET /rest/v1/conversation_members*", 200, &people), ("GET /rest/v1/messages*", 200, &rows),
    ]);
    open_group(&mut app)?;
    app.wait_for("text:Lan · Kế toán")?;
    app.wait_until("the wait shows", SOON, waits)?;
    app.type_text("text:Nhắn tin", "Chào")?;
    app.press("role:button[Gửi]")?;
    app.settle();
    assert!(sent(&network, "send_message").is_empty(), "it is not time yet");
    Ok(())
}

#[test]
fn a_member_writes_once_the_time_is_over() -> Result<(), String> {
    let (list, people, rows) = (as_member(r#""members_write":true"#), slow_group(10), said(8));
    let (mut app, network) = against(&[
        ("POST /rest/v1/rpc/list_conversations", 200, &list), FRIENDS, READ,
        ("GET /rest/v1/conversation_members*", 200, &people), ("GET /rest/v1/messages*", 200, &rows),
    ]);
    open_group(&mut app)?;
    app.wait_until("the wait shows", SOON, waits)?;
    app.type_text("text:Nhắn tin", "Chào")?;
    app.wait_until("the wait is over", SOON, |screen| !waits(screen))?;
    app.press("role:button[Gửi]")?;
    app.wait_until("it is sent", SOON, |_| !sent(&network, "send_message").is_empty())
}

#[test]
fn the_owner_slows_the_group_and_tags_a_member() -> Result<(), String> {
    let (mut app, network) = against(&[
        LIST, FRIENDS, READ, HISTORY, IN_GROUP,
        ("POST /rest/v1/rpc/set_slow_mode", 204, ""),
        ("POST /rest/v1/rpc/set_member_tag", 400, r#"{"code":"CW009","message":"not allowed"}"#),
    ]);
    open_group(&mut app)?;
    app.press("role:button[Chi tiết]")?;
    app.press("role:button[30 giây]")?;
    app.wait_until("it is slow", SOON, |_| !sent(&network, "set_slow_mode").is_empty())?;
    assert_eq!(sent(&network, "set_slow_mode")[0], serde_json::json!({ "p_conversation_id": "g1", "p_seconds": 30 }));
    app.press("role:button[Thành viên (2)]")?;
    choose(&mut app, "Đặt nhãn");
    app.press("role:button[Quản lý]")?;
    app.type_text("text:Ví dụ: Kế toán", "Thủ quỹ")?;
    app.press("role:button[Lưu]")?;
    app.wait_until("the tag is sent", SOON, |_| !sent(&network, "set_member_tag").is_empty())?;
    assert_eq!(sent(&network, "set_member_tag")[0]["p_tag"], "Thủ quỹ");
    // The server said no: the page stays, and says why.
    app.wait_for("text:Nhãn thành viên")
}
