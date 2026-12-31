//! Two-step verification: signing in with it, turning it on and off.

use super::*;

const OWES: &str = r#"{"access_token":"half","refresh_token":"r1","expires_in":3600,"user":{"id":"me","factors":[{"id":"f0","status":"unverified","factor_type":"totp"},{"id":"f1","status":"verified","factor_type":"totp"}]}}"#;
const BY_PASSWORD: (&str, u16, &str) = ("POST /auth/v1/token?grant_type=password", 200, OWES);
const ASKED: (&str, u16, &str) = ("POST /auth/v1/factors/f1/challenge", 200, r#"{"id":"ch1","type":"totp","expires_at":1}"#);
const PASSED: (&str, u16, &str) = (
    "POST /auth/v1/factors/f1/verify",
    200,
    r#"{"access_token":"whole","refresh_token":"r2","expires_in":3600,"user":{"id":"me","factors":[{"id":"f1","status":"verified"}]}}"#,
);
const WRONG: (&str, u16, &str) = ("POST /auth/v1/factors/f1/verify", 422, r#"{"error_code":"mfa_verification_failed"}"#);
const IS_ON: (&str, u16, &str) =
    ("GET /auth/v1/user", 200, r#"{"id":"me","email":"a@b.vn","factors":[{"id":"f1","status":"verified"}]}"#);
const HAS_PASSWORD: (&str, u16, &str) = ("POST /rest/v1/rpc/has_password", 200, "true");
const RECOVERY: (&str, u16, &str) = ("POST /rest/v1/rpc/new_recovery_code", 200, r#""12345678901234567890""#);
const CODE: &str = "text:Mã xác minh";
const CODE_AGAIN: &str = "text:Mã xác minh hai bước";

fn against(storage: Arc<MemoryStorage>, routes: &[(&str, u16, &str)]) -> (Headless, Arc<StubNetwork>) {
    let routes = routes.iter().map(|(route, status, body)| on_server(route, answer(*status, body)));
    let network = Arc::new(StubNetwork::new(routes));
    (launch_against(Os::Android, storage, network.clone(), None), network)
}

/// The requests to the address that ends so: who asked, and what was sent.
fn sent(network: &StubNetwork, method: &str, path: &str) -> Vec<(String, String)> {
    let requests = network.requests();
    let to = requests.iter().filter(|request| request.method == method && request.url.ends_with(path));
    to.map(|request| {
        let token = request.headers.iter().find(|(name, _)| name.eq_ignore_ascii_case("authorization"));
        let body = match &request.body {
            HttpBody::Bytes(bytes) => String::from_utf8_lossy(bytes).into_owned(),
            _ => String::new(),
        };
        (token.map(|(_, value)| value.replace("Bearer ", "")).unwrap_or_default(), body)
    })
    .collect()
}

fn sign_in(app: &mut Headless) -> Result<(), String> {
    app.type_text("text:Email hoặc số điện thoại", "a@b.vn")?;
    app.type_text("text:Mật khẩu", "matkhau123")?;
    app.press("role:button[Đăng nhập]")?;
    app.wait_for("text:Xác minh hai bước")
}

fn open_settings(app: &mut Headless) -> Result<(), String> {
    open_tab(app, ACCOUNT)?;
    app.press("role:button[Xác minh hai bước]")
}

#[test]
fn the_password_alone_does_not_let_in() -> Result<(), String> {
    let storage = MemoryStorage::new(None);
    let (mut app, network) = against(storage.clone(), &[BY_PASSWORD, ASKED, PASSED, LIST, FRIENDS]);
    sign_in(&mut app)?;
    assert!(!storage.entries().contains_key("session"), "nothing is kept before the code");
    app.type_text(CODE, "123 456")?;
    app.press("role:button[Tiếp tục]")?;
    app.wait_for("Chào bạn")?;
    let given = sent(&network, "POST", "/verify");
    assert_eq!(given.len(), 1);
    assert_eq!(given[0].0, "half");
    assert!(given[0].1.contains(r#""challenge_id":"ch1""#) && given[0].1.contains(r#""code":"123456""#), "{}", given[0].1);
    assert!(sent(&network, "POST", "/list_conversations").iter().all(|(token, _)| token == "whole"));
    assert!(storage.entries()["session"].contains("whole"));
    Ok(())
}

#[test]
fn a_wrong_code_is_asked_for_again() -> Result<(), String> {
    let (mut app, network) = against(MemoryStorage::new(None), &[BY_PASSWORD, ASKED, WRONG, LOGOUT]);
    sign_in(&mut app)?;
    app.type_text(CODE, "123")?;
    app.press("role:button[Tiếp tục]")?;
    app.wait_for("Nhập mã 6 số trong ứng dụng xác thực, hoặc mã khôi phục 20 số.")?;
    assert!(sent(&network, "POST", "/challenge").is_empty());
    app.type_text("text:123", "456")?;
    app.press("role:button[Tiếp tục]")?;
    app.wait_for("Mã không đúng. Nhập mã đang hiện trong ứng dụng xác thực.")?;
    // Going back ends the session that nobody used.
    app.press("role:button[Quay lại]")?;
    app.wait_for("role:button[Đăng nhập]")?;
    let until = std::time::Instant::now() + SOON;
    while sent(&network, "POST", "/logout?scope=local").is_empty() {
        assert!(std::time::Instant::now() < until, "the session stays");
        app.settle();
    }
    assert_eq!(sent(&network, "POST", "/logout?scope=local")[0].0, "half");
    Ok(())
}

#[test]
fn the_recovery_code_lets_in_without_the_authenticator() -> Result<(), String> {
    let route = "POST /rest/v1/rpc/use_recovery_code";
    let (mut app, _) = against(MemoryStorage::new(None), &[BY_PASSWORD, (route, 200, "false")]);
    sign_in(&mut app)?;
    app.type_text(CODE, "1234 5678 9012 3456 7890")?;
    app.press("role:button[Tiếp tục]")?;
    app.wait_for("Mã khôi phục không đúng.")?;

    let (mut app, _) = against(MemoryStorage::new(None), &[BY_PASSWORD, (route, 400, r#"{"code":"CW029"}"#)]);
    sign_in(&mut app)?;
    app.type_text(CODE, "12345678901234567890")?;
    app.press("role:button[Tiếp tục]")?;
    app.wait_for("Bạn đã nhập sai quá nhiều lần. Thử lại sau 10 phút.")?;

    let (mut app, network) = against(MemoryStorage::new(None), &[BY_PASSWORD, (route, 200, "true"), LIST, FRIENDS]);
    sign_in(&mut app)?;
    app.type_text(CODE, "1234 5678 9012 3456 7890")?;
    app.press("role:button[Tiếp tục]")?;
    app.wait_for("Chào bạn")?;
    assert_eq!(sent(&network, "POST", "/use_recovery_code"), [("half".to_owned(), r#"{"p_code":"12345678901234567890"}"#.to_owned())]);
    Ok(())
}

#[test]
fn google_is_not_enough_either() -> Result<(), String> {
    let offered = ("GET /auth/v1/settings", 200, r#"{"external":{"google":true}}"#);
    let exchanged = ("POST /auth/v1/token?grant_type=pkce", 200, OWES);
    let settled = ("POST /rest/v1/rpc/google_waits", 200, "false");
    let (mut app, network) =
        against(MemoryStorage::new(None), &[offered, exchanged, ASKED, PASSED, settled, ME, LIST, FRIENDS]);
    app.wait_for("role:button[Tiếp tục với Google]")?;
    app.press("role:button[Tiếp tục với Google]")?;
    app.settle();
    app.open_with_url("chatwave://auth?code=abc")?;
    app.wait_for("text:Xác minh hai bước")?;
    assert!(sent(&network, "POST", "/google_waits").is_empty(), "the server would refuse it");
    app.type_text(CODE, "123456")?;
    app.press("role:button[Tiếp tục]")?;
    app.wait_for("Chào bạn")?;
    assert_eq!(sent(&network, "POST", "/google_waits")[0].0, "whole");
    Ok(())
}

#[test]
fn a_forgotten_password_needs_the_code_too() -> Result<(), String> {
    let mail = ("POST /auth/v1/verify", 200, OWES);
    let weak = ("PUT /auth/v1/user", 422, r#"{"error_code":"weak_password"}"#);
    let (mut app, network) = against(MemoryStorage::new(None), &[RECOVER, mail, ASKED, PASSED, weak]);
    ask_for_a_code(&mut app)?;
    app.wait_for("text:Xác minh hai bước")?;
    assert!(sent(&network, "PUT", "/user").is_empty());
    app.type_text(CODE, "123456")?;
    app.press("role:button[Tiếp tục]")?;
    // Back where another password can be typed; no code is asked for again.
    app.wait_for("Mật khẩu quá yếu.")?;
    app.press("role:button[Đổi mật khẩu]")?;
    app.wait_for("Mật khẩu quá yếu.")?;
    let until = std::time::Instant::now() + SOON;
    while sent(&network, "PUT", "/user").len() < 2 {
        assert!(std::time::Instant::now() < until);
        app.settle();
    }
    assert!(sent(&network, "PUT", "/user").iter().all(|(token, _)| token == "whole"));

    let (mut app, _) = against(MemoryStorage::new(None), &[RECOVER, mail, ASKED, PASSED, ("PUT /auth/v1/user", 200, "{}"), LIST, FRIENDS]);
    ask_for_a_code(&mut app)?;
    app.wait_for("text:Xác minh hai bước")?;
    app.type_text(CODE, "123456")?;
    app.press("role:button[Tiếp tục]")?;
    app.wait_for("Chào bạn")
}

#[test]
fn it_is_turned_on_with_an_authenticator_app() -> Result<(), String> {
    let left = ("GET /auth/v1/user", 200, r#"{"id":"me","email":"a@b.vn","factors":[{"id":"f0","status":"unverified"}]}"#);
    let added = (
        "POST /auth/v1/factors",
        200,
        r#"{"id":"f1","type":"totp","totp":{"qr_code":"<svg/>","secret":"ABCDEFGHIJKLMNOP","uri":"otpauth://totp/Wave:a@b.vn?secret=ABCDEFGHIJKLMNOP&issuer=Wave"}}"#,
    );
    let storage = signed_in();
    let (mut app, network) = against(
        storage.clone(),
        &[LIST, FRIENDS, ME, left, HAS_PASSWORD, CONFIRMED, LOGOUT, ("DELETE /auth/v1/factors/f0", 200, "{}"), added, ASKED, PASSED, RECOVERY],
    );
    open_settings(&mut app)?;
    app.wait_for("text:Đang tắt")?;
    app.type_text("text:Mật khẩu hiện tại", "matkhau123")?;
    app.press("role:button[Bật xác minh hai bước]")?;
    app.wait_for("text:ABCD EFGH IJKL MNOP")?;
    assert_eq!(sent(&network, "DELETE", "/f0").len(), 1, "what an earlier try left goes first");
    app.press("role:button[Mở ứng dụng xác thực]")?;
    app.settle();
    assert!(app.screen().opened_urls().last().is_some_and(|url| url.starts_with("otpauth://totp/Wave")));
    app.type_text("text:Mã 6 số", "123456")?;
    app.press("role:button[Xác nhận]")?;
    app.wait_for("text:1234 5678 9012 3456 7890")?;
    app.wait_for("text:Đang bật")?;
    assert_eq!(sent(&network, "POST", "/new_recovery_code")[0].0, "whole");
    assert!(storage.entries()["session"].contains("whole"));
    Ok(())
}

#[test]
fn a_first_code_that_is_wrong_turns_nothing_on() -> Result<(), String> {
    let added = ("POST /auth/v1/factors", 200, r#"{"id":"f1","totp":{"secret":"ABCD","uri":"otpauth://totp/Wave"}}"#);
    let (mut app, _) = against(signed_in(), &[LIST, FRIENDS, ME, EMAIL, HAS_PASSWORD, CONFIRMED, LOGOUT, added, ASKED, WRONG]);
    open_settings(&mut app)?;
    app.wait_for("text:Đang tắt")?;
    app.type_text("text:Mật khẩu hiện tại", "matkhau123")?;
    app.press("role:button[Bật xác minh hai bước]")?;
    app.type_text("text:Mã 6 số", "123456")?;
    app.press("role:button[Xác nhận]")?;
    app.wait_for("Mã không đúng. Nhập mã đang hiện trong ứng dụng xác thực.")?;
    app.press("role:button[Hủy]")?;
    app.wait_for("text:Đang tắt")
}

#[test]
fn turning_it_off_needs_the_password_and_a_code() -> Result<(), String> {
    let (mut app, network) = against(
        signed_in(),
        &[LIST, FRIENDS, ME, IS_ON, HAS_PASSWORD, BY_PASSWORD, LOGOUT, ASKED, PASSED, RECOVERY, ("DELETE /auth/v1/factors/f1", 200, "{}")],
    );
    open_settings(&mut app)?;
    app.wait_for("text:Đang bật")?;
    app.type_text("text:Mật khẩu hiện tại", "matkhau123")?;
    // Not without the code.
    let _ = app.press("role:button[Tạo mã khôi phục mới]");
    app.settle();
    assert!(sent(&network, "POST", "/token?grant_type=password").is_empty());
    app.type_text(CODE_AGAIN, "123456")?;
    app.press("role:button[Tạo mã khôi phục mới]")?;
    app.wait_for("text:1234 5678 9012 3456 7890")?;
    app.type_text("text:Mật khẩu hiện tại", "matkhau123")?;
    app.type_text(CODE_AGAIN, "654321")?;
    choose(&mut app, "Tắt");
    app.press("role:button[Tắt xác minh hai bước]")?;
    app.wait_for("text:Đang tắt")?;
    assert_eq!(sent(&network, "DELETE", "/f1")[0].0, "whole");
    Ok(())
}

#[test]
fn changing_the_password_asks_for_the_code() -> Result<(), String> {
    let (mut app, network) = against(
        signed_in(),
        &[LIST, FRIENDS, ME, IS_ON, HAS_PASSWORD, BY_PASSWORD, LOGOUT, ASKED, PASSED, ("PUT /auth/v1/user", 200, "{}")],
    );
    open_security(&mut app)?;
    app.wait_for("text:a@b.vn")?;
    app.type_text(CODE_AGAIN, "123456")?;
    app.type_text("text:Mật khẩu mới", "matkhaumoi1")?;
    app.press("role:button[Đổi mật khẩu]")?;
    app.wait_for("Đã lưu mật khẩu mới.")?;
    assert_eq!(sent(&network, "PUT", "/user")[0].0, "whole");
    Ok(())
}

#[test]
fn google_confirms_with_the_code_where_there_is_no_password() -> Result<(), String> {
    let exchanged = ("POST /auth/v1/token?grant_type=pkce", 200, OWES);
    let none = ("POST /rest/v1/rpc/has_password", 200, "false");
    let (mut app, network) = against(
        signed_in(),
        &[LIST, FRIENDS, ME, IS_ON, none, exchanged, LOGOUT, ASKED, PASSED, ("PUT /auth/v1/user", 200, "{}")],
    );
    open_tab(&mut app, ACCOUNT)?;
    app.press("role:button[Tài khoản]")?;
    app.wait_for("role:button[Xác nhận bằng Google]")?;
    app.press("role:button[Xác nhận bằng Google]")?;
    app.settle();
    app.open_with_url("chatwave://auth?code=abc")?;
    app.wait_for("Google đã xác nhận. Nhập thêm mã xác minh hai bước.")?;
    app.type_text("text:Mật khẩu mới", "matkhaumoi1")?;
    app.type_text(CODE_AGAIN, "123456")?;
    app.press("role:button[Tạo mật khẩu]")?;
    app.wait_for("Đã lưu mật khẩu mới.")?;
    assert_eq!(sent(&network, "PUT", "/user")[0].0, "whole");
    Ok(())
}

#[test]
fn a_session_that_owes_the_code_says_so() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/mute_for", 400, r#"{"code":"CW038"}"#)]);
    open_lan(&mut app)?;
    app.press("role:button[Chi tiết]")?;
    app.wait_for("text:Thiết lập tin nhắn")?;
    choose(&mut app, "30 phút");
    app.press("role:switch[Thông báo tin nhắn]")?;
    app.wait_for("Cần mã xác minh hai bước. Đăng xuất rồi đăng nhập lại.")
}
