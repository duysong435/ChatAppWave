//! Labels for chats, and chats marked as unread.

use super::{strangers::{against, sent}, *};

const MINE: (&str, u16, &str) = (
    "POST /rest/v1/rpc/my_marks",
    200,
    r#"{"labels":[{"id":"l1","name":"Gia đình","color":3,"chats":["g1"]},{"id":"l2","name":"Việc","color":0,"chats":[]}],"unread":["g1"],"hidden":{"pin":false,"chats":[]},"stars":[]}"#,
);

#[test]
fn a_label_shows_only_its_chats() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, MINE]);
    app.wait_for("text:Lan")?;
    app.wait_for("Nhãn Gia đình")?;
    app.press("role:button[Gia đình]")?;
    app.settle();
    assert!(!app.shows("Lan"));
    assert!(app.shows("Nhóm Hè"));
    app.press("role:button[Việc]")?;
    app.wait_for("text:Không có cuộc trò chuyện nào ở đây.")
}

#[test]
fn a_new_label_is_made_for_a_chat() -> Result<(), String> {
    let (mut app, network) = against(&[LIST, FRIENDS, ("POST /rest/v1/rpc/save_label", 204, "")]);
    app.wait_for("text:Lan")?;
    choose(&mut app, "Gắn nhãn");
    app.long_press("text:Lan")?;
    app.press("role:button[Tạo nhãn mới]")?;
    app.type_text("text:Tên nhãn", " Bạn thân ")?;
    app.press("role:button[Lam]")?;
    app.press("role:button[Nhóm Hè]")?;
    app.press("role:button[Lưu]")?;
    // Back on the chat's labels: it has the new one.
    app.wait_for("role:button[Bạn thân, đã gắn]")?;
    let saved = sent(&network, "save_label");
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0]["p_name"], "Bạn thân");
    assert_eq!(saved[0]["p_color"], 5);
    assert_eq!(saved[0]["p_conversations"], serde_json::json!(["c1", "g1"]));
    Ok(())
}

#[test]
fn a_label_is_put_on_a_chat_and_a_refusal_is_told() -> Result<(), String> {
    let refused = r#"{"code":"CW005","message":"no such label or chat"}"#;
    let (mut app, network) = against(&[LIST, FRIENDS, MINE, ("POST /rest/v1/rpc/label_chat", 400, refused)]);
    app.wait_for("text:Lan")?;
    choose(&mut app, "Gắn nhãn");
    app.long_press("text:Lan")?;
    app.press("role:button[Việc]")?;
    app.wait_for("Không tìm thấy, hoặc bạn không còn quyền.")?;
    // It is not on the chat: pressed again, it is asked for again.
    app.press("role:button[Việc]")?;
    app.settle();
    let put = serde_json::json!({ "p_id": "l2", "p_conversation_id": "c1", "p_on": true });
    assert_eq!(sent(&network, "label_chat"), [put.clone(), put]);
    Ok(())
}

#[test]
fn a_label_is_deleted() -> Result<(), String> {
    let (mut app, network) = against(&[LIST, FRIENDS, MINE, ("POST /rest/v1/rpc/delete_label", 204, "")]);
    app.wait_for("role:button[Gia đình]")?;
    app.press("role:button[Sửa nhãn]")?;
    app.press("text:Việc")?;
    choose(&mut app, "Xóa nhãn");
    app.press("role:button[Xóa nhãn]")?;
    app.settle();
    assert_eq!(sent(&network, "delete_label"), [serde_json::json!({ "p_id": "l2" })]);
    assert!(!app.shows("Việc"));
    Ok(())
}

#[test]
fn a_chat_is_marked_as_unread_until_it_is_opened() -> Result<(), String> {
    let read = CONVERSATIONS.replace(r#""unread":3"#, r#""unread":0"#);
    let (mut app, network) = against(&[
        ("POST /rest/v1/rpc/list_conversations", 200, read.as_str()),
        FRIENDS,
        HISTORY,
        ("POST /rest/v1/rpc/mark_unread", 204, ""),
    ]);
    app.wait_for("text:Lan")?;
    choose(&mut app, "Đánh dấu chưa đọc");
    app.long_press("text:Lan")?;
    app.settle();
    app.press("role:button[Chưa đọc]")?;
    app.settle();
    assert!(app.shows("Lan"));
    assert!(!app.shows("Nhóm Hè"));
    app.press("text:Lan")?;
    app.wait_for("Khỏe không?")?;
    app.settle();
    let marks: Vec<_> = sent(&network, "mark_unread").into_iter().map(|body| body["p_unread"].clone()).collect();
    assert_eq!(marks, [true, false]);
    Ok(())
}
