//! The user's flows on the real engine, headless, against a stubbed server.

use std::{sync::Arc, time::Duration};

use nsh_engine::{EngineConfig, Root};
use nsh_testing::{DialogAnswer, Headless, MemoryStorage, StubNetwork, StubResponse};

const SOON: Duration = Duration::from_secs(5);
const SERVER: &str = "https://test.supabase.co";
const SESSION: &str = r#"{"access_token":"t","refresh_token":"r","expires_at_ms":9e15,"user_id":"me"}"#;
const CONVERSATIONS: &str = r#"[
{"id":"c1","is_group":false,"title":"Lan","is_owner":false,"member_count":2,"peer_id":"u2","peer_read_seq":2,"last_body":"Chào bạn","last_deleted":false,"last_sender_id":"u2","last_sender_name":"Lan","last_at":"2026-12-28T10:00:00+00:00","unread":3},
{"id":"g1","is_group":true,"title":"Nhóm Hè","is_owner":true,"member_count":2,"peer_id":null,"peer_read_seq":null,"last_body":"Đi đâu?","last_deleted":false,"last_sender_id":"u2","last_sender_name":"Lan","last_at":"2026-12-28T09:00:00+00:00","unread":0}]"#;
const PEOPLE: &str = r#"[{"id":"u2","username":"lan","display_name":"Lan","state":"friend"},{"id":"u3","username":"minh","display_name":"Minh","state":"incoming"}]"#;
const MEMBERS: &str = r#"[{"is_owner":true,"profile":{"id":"me","username":"toi","display_name":"Tôi"}},{"is_owner":false,"profile":{"id":"u2","username":"lan","display_name":"Lan"}}]"#;
const MESSAGES: &str = r#"[{"id":"m1","seq":1,"conversation_id":"c1","sender_id":"u2","body":"Khỏe không?","created_at":"2026-12-28T10:00:00+00:00"}]"#;

fn answer(status: u16, body: &str) -> StubResponse {
    let mut response = StubResponse::default();
    response.status = status;
    response.body = body.as_bytes().to_vec();
    response
}

fn start(session: bool, routes: &[(&str, u16, &str)]) -> Headless {
    launch(MemoryStorage::new(session.then(|| ("session".to_owned(), SESSION.to_owned()))), routes)
}

/// Starts the app over what an earlier run left in `storage`.
fn launch(storage: Arc<MemoryStorage>, routes: &[(&str, u16, &str)]) -> Headless {
    let session = storage.entries().contains_key("session");
    let routes = routes.iter().map(|(route, status, body)| {
        let (method, path) = route.split_once(' ').unwrap();
        (format!("{method} {SERVER}{path}"), answer(*status, body))
    });
    let mut app = Headless::start(EngineConfig {
        network: Some(Arc::new(StubNetwork::new(routes))),
        storage: Some(storage),
        ..EngineConfig::new(Root::of::<crate::App>())
    })
    .unwrap();
    // The first frame.
    app.wait_for(if session { "Tạo nhóm" } else { "ChatWave" }).unwrap();
    app
}

const LIST: (&str, u16, &str) = ("POST /rest/v1/rpc/list_conversations", 200, CONVERSATIONS);
const FRIENDS: (&str, u16, &str) = ("POST /rest/v1/rpc/list_people", 200, PEOPLE);
const READ: (&str, u16, &str) = ("POST /rest/v1/rpc/mark_read", 204, "");
const IN_GROUP: (&str, u16, &str) = ("GET /rest/v1/conversation_members*", 200, MEMBERS);
const HISTORY: (&str, u16, &str) = ("GET /rest/v1/messages*", 200, MESSAGES);

#[test]
fn signing_in_shows_the_conversations() -> Result<(), String> {
    let token = r#"{"access_token":"t","refresh_token":"r","expires_in":3600,"user":{"id":"me"}}"#;
    let mut app = start(false, &[("POST /auth/v1/token?grant_type=password", 200, token), LIST, FRIENDS]);
    app.wait_for("role:button[Đăng nhập]")?;
    app.type_text("text:Email", "a@b.vn")?;
    app.type_text("text:Mật khẩu", "matkhau123")?;
    app.press("role:button[Đăng nhập]")?;
    app.wait_for("Lan")?;
    app.wait_for("Chào bạn")?;
    Ok(())
}

#[test]
fn a_wrong_password_is_explained() -> Result<(), String> {
    let refused = r#"{"code":400,"error_code":"invalid_credentials","msg":"Invalid login credentials"}"#;
    let mut app = start(false, &[("POST /auth/v1/token?grant_type=password", 400, refused)]);
    app.type_text("text:Email", "a@b.vn")?;
    app.type_text("text:Mật khẩu", "sai")?;
    app.press("role:button[Đăng nhập]")?;
    app.wait_for("Email hoặc mật khẩu không đúng.")
}

#[test]
fn a_bad_username_is_not_sent() -> Result<(), String> {
    let mut app = start(false, &[]);
    app.press("Chưa có tài khoản")?;
    app.type_text("text:Email", "a@b.vn")?;
    app.type_text("text:Tên người dùng", "x y")?;
    app.type_text("text:Mật khẩu", "matkhau123")?;
    app.press("role:button[Tạo tài khoản]")?;
    app.wait_for("text:Tên người dùng: 3-20 ký tự, chỉ gồm a-z, 0-9 và _.")
}

#[test]
fn a_message_is_sent_and_back_returns_to_the_list() -> Result<(), String> {
    let stored = r#"{"id":"m2","seq":2,"conversation_id":"c1","sender_id":"me","body":"Mình khỏe","created_at":"2026-12-28T10:01:00+00:00"}"#;
    let mut app = start(true, &[LIST, FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/send_message", 200, stored)]);
    app.wait_for("Lan")?;
    app.press("Lan")?;
    app.wait_for("Khỏe không?")?;
    app.type_text("text:Nhắn tin", "Mình khỏe")?;
    app.press("role:button[Gửi]")?;
    app.wait_for("Mình khỏe")?;
    app.back()?;
    app.wait_for("text:Bạn: Mình khỏe")
}

#[test]
fn a_message_that_cannot_be_sent_offers_a_retry() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/send_message", 403, "{}")]);
    app.wait_for("Lan")?;
    app.press("Lan")?;
    app.wait_for("Khỏe không?")?;
    app.type_text("text:Nhắn tin", "Alo")?;
    app.press("role:button[Gửi]")?;
    app.wait_for("Chưa gửi được. Chạm để gửi lại.")?;
    assert!(app.shows("Alo"));
    Ok(())
}

#[test]
fn the_list_shows_unread_and_opening_reads_it() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, READ, HISTORY]);
    app.wait_for("text:3")?;
    app.wait_for("text:Lan: Đi đâu?")?;
    app.press("Chào bạn")?;
    app.wait_for("Khỏe không?")?;
    app.back()?;
    app.wait_for_gone("text:3", SOON)
}

#[test]
fn a_request_is_answered_and_a_friend_opens_a_chat() -> Result<(), String> {
    let mut app = start(true, &[
        LIST,
        FRIENDS,
        READ,
        HISTORY,
        ("POST /rest/v1/rpc/add_friend", 204, ""),
        ("POST /rest/v1/rpc/start_direct_chat", 200, "\"c1\""),
    ]);
    app.wait_for("Bạn bè (1)")?;
    app.press("Bạn bè (1)")?;
    app.wait_for("Minh")?;
    app.press("role:button[Đồng ý]")?;
    app.press("role:button[Nhắn tin]")?;
    app.wait_for("Khỏe không?")
}

#[test]
fn asking_a_stranger_who_blocked_is_explained() -> Result<(), String> {
    let found = r#"[{"id":"u9","username":"hoa","display_name":"Hoa"}]"#;
    let mut app = start(true, &[
        LIST,
        FRIENDS,
        ("GET /rest/v1/profiles*", 200, found),
        ("POST /rest/v1/rpc/add_friend", 400, r#"{"code":"CW002"}"#),
    ]);
    app.wait_for("Bạn bè (1)")?;
    app.press("Bạn bè (1)")?;
    app.type_text("text:Tìm theo tên người dùng", "hoa")?;
    app.wait_for("@hoa")?;
    app.press("role:button[Kết bạn]")?;
    app.wait_for("Không thể kết bạn với người này.")
}

#[test]
fn a_group_is_made_from_friends() -> Result<(), String> {
    let mut app = start(true, &[
        LIST,
        FRIENDS,
        HISTORY,
        IN_GROUP,
        ("POST /rest/v1/rpc/create_group", 200, "\"g1\""),
    ]);
    app.wait_for("Bạn bè (1)")?;
    app.press("role:button[Tạo nhóm]")?;
    app.type_text("text:Tên nhóm", "Nhóm Hè")?;
    // A request is not a friend yet.
    assert!(!app.shows("Minh"));
    app.press("text:Chọn")?;
    app.wait_for("text:Chọn bạn bè (1)")?;
    app.press("role:button[Tạo nhóm]")?;
    app.wait_for("Khỏe không?")
}

#[test]
fn the_owner_sees_members_and_can_remove_them() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, HISTORY, IN_GROUP]);
    app.wait_for("Nhóm Hè")?;
    app.press("Nhóm Hè")?;
    app.wait_for("Khỏe không?")?;
    app.press("role:button[Chi tiết]")?;
    app.wait_for("text:Thành viên (2)")?;
    app.wait_for("text:@toi · trưởng nhóm")?;
    assert_eq!(app.screen().count("role:button[Xóa]")?, 1);
    Ok(())
}

/// Answers every dialog with the button that says `label`.
fn choose(app: &mut Headless, label: &'static str) {
    app.on_dialog(move |_| DialogAnswer::Press(label.to_owned()));
}

fn signed_in() -> Arc<MemoryStorage> {
    MemoryStorage::new([("session".to_owned(), SESSION.to_owned())])
}

/// Opens the chat with Lan, whose history shows.
fn open_lan(app: &mut Headless) -> Result<(), String> {
    app.wait_for("Lan")?;
    app.press("Lan")?;
    app.wait_for("Khỏe không?")
}

fn write(app: &mut Headless, body: &str) -> Result<(), String> {
    app.type_text("text:Nhắn tin", body)?;
    app.press("role:button[Gửi]")
}

#[test]
fn a_message_written_offline_is_sent_after_a_restart() -> Result<(), String> {
    let storage = signed_in();
    let mut app = launch(storage.clone(), &[LIST, FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/send_message", 503, "{}")]);
    open_lan(&mut app)?;
    write(&mut app, "Mai gặp")?;
    app.wait_for("Chờ kết nối, sẽ tự gửi lại.")?;
    drop(app);
    let unsent: serde_json::Value = serde_json::from_str(&storage.entries()["chat:unsent"]).unwrap();
    assert_eq!(unsent[0]["body"], "Mai gặp");

    // Sent under the id it had, or a lost answer would send it twice.
    let stored = format!(
        r#"{{"id":{},"seq":9,"conversation_id":"c1","sender_id":"me","body":"Mai gặp","created_at":"2026-12-28T10:05:00+00:00"}}"#,
        unsent[0]["id"],
    );
    let mut app = launch(storage.clone(), &[LIST, FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/send_message", 200, &stored)]);
    open_lan(&mut app)?;
    app.wait_for("Mai gặp")?;
    app.wait_until("the message is stored", SOON, |_| !storage.entries().contains_key("chat:unsent"))?;
    assert!(!app.shows("Chờ kết nối, sẽ tự gửi lại.") && !app.shows("Đang gửi…"));
    Ok(())
}

#[test]
fn what_was_read_shows_without_a_server_until_signing_out() -> Result<(), String> {
    let storage = signed_in();
    let mut app = launch(storage.clone(), &[LIST, FRIENDS, READ, HISTORY]);
    open_lan(&mut app)?;
    drop(app);

    let mut app = launch(storage.clone(), &[]);
    app.wait_for("Nhóm Hè")?;
    open_lan(&mut app)?;
    app.back()?;
    choose(&mut app, "Đăng xuất");
    app.press("role:button[Tài khoản]")?;
    app.press("role:button[Đăng xuất]")?;
    app.wait_for("role:button[Đăng nhập]")?;
    assert!(storage.entries().is_empty(), "{:?}", storage.entries().keys());
    Ok(())
}

#[test]
fn a_reply_shows_what_it_answers() -> Result<(), String> {
    let stored = r#"{"id":"m2","seq":2,"conversation_id":"c1","sender_id":"me","body":"Mình khỏe","created_at":"2026-12-28T10:01:00+00:00","reply_to":"m1"}"#;
    let mut app = start(true, &[LIST, FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/send_message", 200, stored)]);
    open_lan(&mut app)?;
    choose(&mut app, "Trả lời");
    app.long_press("Khỏe không?")?;
    app.wait_for("text:Trả lời Lan: Khỏe không?")?;
    write(&mut app, "Mình khỏe")?;
    app.wait_for("text:Lan: Khỏe không?")?;
    app.wait_for_gone("text:Trả lời Lan: Khỏe không?", SOON)
}

#[test]
fn a_message_is_copied() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, READ, HISTORY]);
    open_lan(&mut app)?;
    choose(&mut app, "Sao chép");
    app.long_press("Khỏe không?")?;
    assert_eq!(app.screen().clipboard(), Some("Khỏe không?"));
    Ok(())
}

#[test]
fn a_refused_message_can_be_discarded() -> Result<(), String> {
    let storage = signed_in();
    let mut app = launch(storage.clone(), &[LIST, FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/send_message", 403, "{}")]);
    open_lan(&mut app)?;
    write(&mut app, "Alo")?;
    app.wait_for("Chưa gửi được. Chạm để gửi lại.")?;
    choose(&mut app, "Xóa tin chưa gửi");
    app.long_press("Alo")?;
    app.wait_for_gone("Alo", SOON)?;
    assert!(!storage.entries().contains_key("chat:unsent"));
    Ok(())
}

const ME: (&str, u16, &str) = ("GET /rest/v1/profiles*", 200, r#"[{"id":"me","username":"toi","display_name":"Tôi"}]"#);
const EMAIL: (&str, u16, &str) = ("GET /auth/v1/user", 200, r#"{"id":"me","email":"a@b.vn"}"#);
const LOGOUT: (&str, u16, &str) = ("POST /auth/v1/logout?scope=local", 204, "");
const CONFIRMED: (&str, u16, &str) = (
    "POST /auth/v1/token?grant_type=password",
    200,
    r#"{"access_token":"t2","refresh_token":"r2","expires_in":3600,"user":{"id":"me"}}"#,
);

fn open_security(app: &mut Headless) -> Result<(), String> {
    app.press("role:button[Tài khoản]")?;
    app.press("role:button[Đổi mật khẩu, xóa tài khoản]")?;
    app.type_text("text:Mật khẩu hiện tại", "matkhau123")
}

#[test]
fn deleting_the_account_needs_the_right_password() -> Result<(), String> {
    let refused = r#"{"error_code":"invalid_credentials"}"#;
    let mut app = start(true, &[LIST, FRIENDS, ME, EMAIL, ("POST /auth/v1/token?grant_type=password", 400, refused)]);
    open_security(&mut app)?;
    choose(&mut app, "Xóa tài khoản");
    app.press("role:button[Xóa tài khoản]")?;
    app.wait_for("Mật khẩu hiện tại không đúng.")
}

#[test]
fn a_deleted_account_leaves_nothing_on_the_device() -> Result<(), String> {
    let storage = signed_in();
    let mut app = launch(storage.clone(), &[
        LIST, FRIENDS, ME, EMAIL, LOGOUT, CONFIRMED,
        ("POST /rest/v1/rpc/delete_account", 204, ""),
    ]);
    open_security(&mut app)?;
    choose(&mut app, "Xóa tài khoản");
    app.press("role:button[Xóa tài khoản]")?;
    app.wait_for("role:button[Đăng nhập]")?;
    assert!(storage.entries().is_empty());
    Ok(())
}

#[test]
fn the_password_is_changed() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, ME, EMAIL, LOGOUT, CONFIRMED, ("PUT /auth/v1/user", 200, "{}")]);
    open_security(&mut app)?;
    app.type_text("text:Mật khẩu mới", "matkhaumoi1")?;
    app.press("role:button[Đổi mật khẩu]")?;
    app.wait_for("Đã đổi mật khẩu.")
}
