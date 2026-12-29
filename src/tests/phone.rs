//! Accounts with a phone number: signing up, in, and a forgotten password.

use super::*;

const TOKEN: &str = r#"{"access_token":"t","refresh_token":"r","expires_in":3600,"user":{"id":"me"}}"#;
const SENT: (&str, u16, &str) = ("POST /auth/v1/signup", 200, r#"{"id":"me","phone":"84912345678"}"#);
const VERIFIED: (&str, u16, &str) = ("POST /auth/v1/verify", 200, TOKEN);
const PASSWORD: (&str, u16, &str) = ("PUT /auth/v1/user", 422, r#"{"error_code":"same_password"}"#);
const NAMED: (&str, u16, &str) = ("POST /rest/v1/rpc/finish_sign_up", 204, "");
const LOGIN: &str = "text:Email hoặc số điện thoại";

fn sign_up(app: &mut Headless) -> Result<(), String> {
    app.press("Chưa có tài khoản")?;
    app.type_text(LOGIN, "091 234 5678")?;
    app.type_text("text:Tên hiển thị (ví dụ: Nguyễn Văn A)", "Nguyễn Văn A")?;
    app.type_text("text:Tên người dùng (để bạn bè tìm)", "nguyenvana")?;
    app.type_text("text:Mật khẩu", "matkhau123")?;
    app.press("role:button[Tạo tài khoản]")
}

fn confirm(app: &mut Headless) -> Result<(), String> {
    app.wait_for("text:Đã gửi mã xác nhận qua SMS đến +84912345678.")?;
    app.type_text("text:Mã trong SMS", "123456")?;
    app.press("role:button[Xác nhận]")
}

fn against(routes: &[(&str, u16, &str)]) -> (Headless, Arc<StubNetwork>) {
    let routes = routes.iter().map(|(route, status, body)| on_server(route, answer(*status, body)));
    let network = Arc::new(StubNetwork::new(routes));
    (launch_against(Os::Android, MemoryStorage::new(None), network.clone(), None), network)
}

/// What was sent to the address that ends so.
fn sent(network: &StubNetwork, path: &str) -> String {
    let requests = network.requests();
    let request = requests.iter().rfind(|request| request.method != "GET" && request.url.ends_with(path)).expect(path);
    match &request.body {
        HttpBody::Bytes(bytes) => String::from_utf8_lossy(bytes).into_owned(),
        _ => String::new(),
    }
}

#[test]
fn an_account_is_made_with_a_number_and_its_code() -> Result<(), String> {
    let (mut app, network) = against(&[SENT, VERIFIED, PASSWORD, NAMED, LIST, FRIENDS]);
    sign_up(&mut app)?;
    confirm(&mut app)?;
    app.wait_for("Chào bạn")?;
    let made = sent(&network, "/signup");
    assert!(made.contains(r#""phone":"+84912345678""#) && !made.contains("email"), "{made}");
    assert!(sent(&network, "/verify").contains(r#""type":"sms""#));
    // Not those of whoever tried the number before.
    assert!(sent(&network, "/auth/v1/user").contains("matkhau123"));
    assert!(sent(&network, "/finish_sign_up").contains("nguyenvana"));
    Ok(())
}

#[test]
fn a_wrong_code_can_be_sent_again() -> Result<(), String> {
    let wrong = ("POST /auth/v1/verify", 403, r#"{"error_code":"otp_expired"}"#);
    let mut app = start(false, &[SENT, wrong, ("POST /auth/v1/resend", 200, "{}")]);
    sign_up(&mut app)?;
    confirm(&mut app)?;
    app.wait_for("Mã không đúng hoặc đã hết hạn.")?;
    app.press("role:button[Gửi lại mã]")?;
    app.wait_for("Đã gửi lại mã.")?;
    app.press("role:button[Quay lại]")?;
    app.wait_for("role:button[Đăng nhập]")
}

#[test]
fn a_username_taken_meanwhile_is_asked_for_again() -> Result<(), String> {
    let taken = ("POST /rest/v1/rpc/finish_sign_up", 400, r#"{"code":"CW017"}"#);
    let (mut app, network) = against(&[SENT, VERIFIED, PASSWORD, taken]);
    sign_up(&mut app)?;
    confirm(&mut app)?;
    app.wait_for("Tên người dùng đã có người dùng. Chọn tên khác.")?;
    app.type_text("text:Tên người dùng khác", "vana2")?;
    app.press("role:button[Xác nhận]")?;
    app.wait_for("Tên người dùng đã có người dùng. Chọn tên khác.")?;
    assert!(sent(&network, "/finish_sign_up").contains("vana2"));
    // The code works once.
    assert_eq!(network.requests().iter().filter(|request| request.url.ends_with("/verify")).count(), 1);
    Ok(())
}

#[test]
fn signing_in_before_the_code_was_entered_asks_for_it() -> Result<(), String> {
    let refused = ("POST /auth/v1/token?grant_type=password", 400, r#"{"error_code":"phone_not_confirmed"}"#);
    let mut app = start(false, &[refused, ("POST /auth/v1/resend", 200, "{}"), VERIFIED, PASSWORD, LIST, FRIENDS]);
    app.type_text(LOGIN, "+84 912 345 678")?;
    app.type_text("text:Mật khẩu", "matkhau123")?;
    app.press("role:button[Đăng nhập]")?;
    confirm(&mut app)?;
    app.wait_for("Chào bạn")
}

#[test]
fn a_server_without_sms_says_so() -> Result<(), String> {
    let mut app = start(false, &[("POST /auth/v1/signup", 400, r#"{"error_code":"phone_provider_disabled"}"#)]);
    sign_up(&mut app)?;
    app.wait_for("Máy chủ chưa bật đăng ký bằng số điện thoại.")
}

#[test]
fn a_username_that_is_taken_is_said_before_the_code() -> Result<(), String> {
    let taken = ("POST /auth/v1/signup", 500, r#"{"code":"23505","message":"the username is taken"}"#);
    let mut app = start(false, &[taken]);
    sign_up(&mut app)?;
    app.wait_for("Tên người dùng đã có người dùng.")
}

#[test]
fn a_bad_number_is_not_sent() -> Result<(), String> {
    let mut app = start(false, &[]);
    app.type_text(LOGIN, "0912")?;
    app.type_text("text:Mật khẩu", "matkhau123")?;
    app.press("role:button[Đăng nhập]")?;
    app.wait_for("Nhập email hoặc số điện thoại hợp lệ.")
}

#[test]
fn a_forgotten_password_is_replaced_by_a_code_from_an_sms() -> Result<(), String> {
    let sent_code = ("POST /auth/v1/otp", 200, "{}");
    let (mut app, network) = against(&[sent_code, VERIFIED, ("PUT /auth/v1/user", 200, "{}"), LIST, FRIENDS]);
    app.press("role:button[Quên mật khẩu]")?;
    app.type_text(LOGIN, "0912345678")?;
    app.press("role:button[Gửi mã]")?;
    app.type_text("text:Mã đã nhận", "123456")?;
    app.type_text("text:Mật khẩu mới", "matkhaumoi1")?;
    app.press("role:button[Đổi mật khẩu]")?;
    app.wait_for("Chào bạn")?;
    assert!(sent(&network, "/otp").contains(r#""create_user":false"#));
    Ok(())
}

#[test]
fn a_change_of_password_signs_in_with_the_number() -> Result<(), String> {
    let user = ("GET /auth/v1/user", 200, r#"{"id":"me","email":"","phone":"84912345678"}"#);
    let routes = [LIST, FRIENDS, ME, user, LOGOUT, CONFIRMED, ("PUT /auth/v1/user", 200, "{}")];
    let routes = routes.iter().map(|(route, status, body)| on_server(route, answer(*status, body)));
    let network = Arc::new(StubNetwork::new(routes));
    let mut app = launch_against(Os::Android, signed_in(), network.clone(), None);
    open_security(&mut app)?;
    app.wait_for("text:+84912345678")?;
    app.type_text("text:Mật khẩu mới", "matkhaumoi1")?;
    app.press("role:button[Đổi mật khẩu]")?;
    app.wait_for("Đã đổi mật khẩu.")?;
    assert!(sent(&network, "/token?grant_type=password").contains(r#""phone":"+84912345678""#));
    Ok(())
}
