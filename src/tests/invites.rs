//! Links to groups, and who has read a message.

use super::*;

const CODE: &str = "abcdefghijklmnopqrst-_";
const INVITE: &str = r#"{"code":"abcdefghijklmnopqrst-_","expires_at":null,"max_uses":10,"uses":3,"approval":true}"#;

fn invited(more: &str) -> String {
    format!(
        r#"{{"conversation_id":"g9","title":"Nhóm Leo Núi","description":"Cuối tuần","avatar_path":null,"member_count":12,"joined":false,{more}}}"#
    )
}

fn open(app: &mut Headless) -> Result<(), String> {
    app.wait_for("Lan")?;
    app.open_with_url(&format!("chatwave://join/{CODE}"))?;
    app.wait_for("text:Nhóm Leo Núi")
}

#[test]
fn a_link_leads_into_a_group() -> Result<(), String> {
    let group = invited(r#""approval":false,"requested":false"#);
    let mut app = start(true, &[
        LIST, FRIENDS, READ, IN_GROUP, HISTORY,
        ("POST /rest/v1/rpc/see_group_invite", 200, &group),
        ("POST /rest/v1/rpc/join_group", 200, r#"{"conversation_id":"g1","joined":true}"#),
    ]);
    open(&mut app)?;
    app.wait_for("text:12 thành viên")?;
    app.press("role:button[Vào nhóm]")?;
    app.wait_for("text:Nhóm Hè")
}

#[test]
fn a_group_may_ask_to_be_asked() -> Result<(), String> {
    let group = invited(r#""approval":true,"requested":false"#);
    let mut app = start(true, &[
        LIST, FRIENDS,
        ("POST /rest/v1/rpc/see_group_invite", 200, &group),
        ("POST /rest/v1/rpc/join_group", 200, r#"{"conversation_id":"g9","joined":false}"#),
    ]);
    open(&mut app)?;
    app.press("role:button[Xin vào nhóm]")?;
    app.wait_for("Đã gửi yêu cầu. Nhóm sẽ hiện trong danh sách khi được duyệt.")
}

#[test]
fn an_old_link_says_so() -> Result<(), String> {
    let mut app =
        start(true, &[LIST, FRIENDS, ("POST /rest/v1/rpc/see_group_invite", 400, r#"{"code":"CW015"}"#)]);
    app.wait_for("Lan")?;
    app.open_with_url(&format!("chatwave://join/{CODE}"))?;
    app.wait_for("Link mời đã hết hạn hoặc bị hủy.")
}

#[test]
fn a_link_in_a_message_opens_in_the_app() -> Result<(), String> {
    let link = crate::invite::link(CODE);
    let rows = history(&[message("m1", 1, "u2", &link, "2026-12-28T10:00:00+00:00", "")]);
    let group = invited(r#""approval":false,"requested":false"#);
    let mut app = start(true, &[
        LIST, FRIENDS, READ, ("GET /rest/v1/messages*", 200, &rows),
        ("POST /rest/v1/rpc/see_group_invite", 200, &group),
    ]);
    app.wait_for("Lan")?;
    app.press("Lan")?;
    // The words, not the bubble around them.
    app.press(&format!("text:{link} >> nth=1"))?;
    app.wait_for("text:Nhóm Leo Núi")
}

#[test]
fn an_owner_shows_the_link_and_lets_people_in() -> Result<(), String> {
    let list = CONVERSATIONS.replace(r#""title":"Nhóm Hè""#, r#""join_requests":1,"title":"Nhóm Hè""#);
    let mut app = start(true, &[
        ("POST /rest/v1/rpc/list_conversations", 200, &list), FRIENDS, READ, IN_GROUP, HISTORY,
        ("POST /rest/v1/rpc/group_invite", 200, INVITE),
        ("POST /rest/v1/rpc/join_requests", 200, r#"[{"id":"u7","username":"hoa","display_name":"Hoa","avatar_path":null}]"#),
        ("POST /rest/v1/rpc/answer_join_request", NO_CONTENT.0, NO_CONTENT.1),
        ("POST /rest/v1/rpc/revoke_group_invite", NO_CONTENT.0, NO_CONTENT.1),
    ]);
    open_group(&mut app)?;
    app.press("text:1 người xin vào nhóm")?;
    app.wait_for("text:Hoa")?;
    app.wait_for("Không hết hạn · 3/10 người đã vào · Phải được duyệt")?;
    app.press("role:button[Duyệt]")?;
    app.wait_for_gone("text:Hoa", SOON)?;
    choose(&mut app, "Hủy link");
    app.press("role:button[Hủy link]")?;
    app.wait_for("Nhóm chưa có link mời nào dùng được.")
}

#[test]
fn a_group_shows_who_has_read() -> Result<(), String> {
    let rows = history(&[message("m5", 5, "me", "Mai đi nhé", "2026-12-28T10:00:00+00:00", "")]);
    let person = |id: &str, name: &str, read: i64, joined: i64| {
        format!(r#"{{"is_owner":false,"last_read_seq":{read},"joined_seq":{joined},"profile":{{"id":"{id}","username":"{id}","display_name":"{name}"}}}}"#)
    };
    let people =
        format!("[{},{},{},{}]", person("me", "Tôi", 5, 0), person("u2", "Lan", 5, 0), person("u3", "Minh", 4, 0), person("u4", "Mới", 9, 5));
    let mut app = start(true, &[
        LIST, FRIENDS, READ, ("GET /rest/v1/conversation_members*", 200, &people), ("GET /rest/v1/messages*", 200, &rows),
    ]);
    app.wait_for("Nhóm Hè")?;
    app.press("Nhóm Hè")?;
    app.wait_for("text:Mai đi nhé")?;
    app.long_press("text:Mai đi nhé")?;
    app.press("role:button[Ai đã xem]")?;
    app.wait_for("text:Đã xem (1)")?;
    app.wait_for("text:Chưa xem (1)")?;
    assert_eq!(app.screen().count("text:Mới")?, 0);
    Ok(())
}
