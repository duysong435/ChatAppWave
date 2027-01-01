//! The app in English.

use super::*;

const GROUP_LIST: (&str, u16, &str) = ("POST /rest/v1/rpc/list_conversations", 200, r#"[
{"id":"g1","is_group":true,"title":"Nhóm Hè","is_owner":true,"member_count":2,"peer_id":null,"peer_read_seq":null,"last_body":"đã thêm Minh","last_event":true,"last_deleted":false,"last_sender_id":"u2","last_sender_name":"Lan","last_at":"2026-12-28T09:00:00+00:00","unread":0},
{"id":"c1","is_group":false,"title":"Lan","is_owner":false,"member_count":2,"peer_id":"u2","peer_read_seq":2,"last_body":"📞 Cuộc gọi thoại nhỡ","last_deleted":false,"last_sender_id":"u2","last_sender_name":"Lan","last_at":"2026-12-28T10:00:00+00:00","unread":1},
{"id":"s1","is_group":false,"title":"Tin nhắn đã lưu","is_saved":true,"is_owner":false,"member_count":1,"peer_id":null,"peer_read_seq":null,"last_body":"📷 Ảnh","last_deleted":false,"last_sender_id":"me","last_sender_name":"Tôi","last_at":"2026-12-28T08:00:00+00:00","unread":0}]"#);

fn in_english() -> Arc<MemoryStorage> {
    MemoryStorage::new([("session", SESSION), ("language", "en")].map(|(key, value)| (key.to_owned(), value.to_owned())))
}

#[test]
fn the_language_is_chosen_and_kept_across_a_restart() -> Result<(), String> {
    let storage = signed_in();
    let mut app = launch(storage.clone(), &[GROUP_LIST, FRIENDS, ME, EMAIL]);
    app.wait_for("text:Lan đã thêm Minh")?;
    open_tab(&mut app, ACCOUNT)?;
    app.press("role:button[Ngôn ngữ]")?;
    app.press("role:radio[English]")?;
    // The page stays open, in the other language.
    app.wait_for("role:radio[English] >> Selected")?;
    app.wait_for("role:radio[Same as system]")?;
    assert_eq!(storage.entries()["language"], "en");
    // And so does the tab under it.
    app.back()?;
    app.wait_for("text:Starred messages")?;
    drop(app);

    let mut app = launch(storage, &[GROUP_LIST, FRIENDS, ME, EMAIL]);
    // What the server words, too.
    app.wait_for("text:Lan added Minh")?;
    app.wait_for("text:📞 Voice call, missed")?;
    app.wait_for("text:Saved messages")?;
    app.wait_for("text:📷 Photo")?;
    app.wait_for("role:button[Groups]")
}

#[test]
fn who_is_not_signed_in_can_choose_too() -> Result<(), String> {
    let mut app = start(false, &[]);
    app.press("role:button[English]")?;
    app.wait_for("role:button[Sign in]")?;
    app.press("role:button[Sign in]")?;
    app.wait_for("text:Enter a valid email address or phone number.")?;
    app.press("role:button[Tiếng Việt]")?;
    app.wait_for("role:button[Đăng nhập]")
}

#[test]
fn everyone_is_named_in_english_as_well() -> Result<(), String> {
    let members = r#"[{"is_owner":true,"profile":{"id":"me","username":"toi","display_name":"Tôi"}},{"is_owner":false,"profile":{"id":"u2","username":"lan","display_name":"Lan"}},{"is_owner":false,"profile":{"id":"u3","username":"minh","display_name":"Minh"}}]"#;
    let server = [LIST, FRIENDS, READ, ("GET /rest/v1/conversation_members*", 200, members), HISTORY];
    let mut app = launch(in_english(), &server);
    app.wait_for("text:Nhóm Hè")?;
    app.press("text:Nhóm Hè")?;
    app.type_text("text:Message", "@Eve")?;
    app.press("role:button[Mention Everyone]")?;
    app.wait_for("text:@Everyone ")
}
