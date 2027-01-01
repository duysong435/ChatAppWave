//! Accounts made with Google: signing up, in, and what stands for a password.

use super::*;

const OFFERED: (&str, u16, &str) = ("GET /auth/v1/settings", 200, r#"{"external":{"google":true,"email":true}}"#);
const LET_IN: (&str, u16, &str) = (
    "POST /auth/v1/token?grant_type=pkce",
    200,
    r#"{"access_token":"g","refresh_token":"r","expires_in":3600,"user":{"id":"me"}}"#,
);
const NEW: (&str, u16, &str) = (
    "GET /rest/v1/profiles*",
    200,
    r#"[{"id":"me","username":"user_0123456789ab","display_name":"Nguyễn Văn A"}]"#,
);
/// Of an account that Google made, or that is settled.
const SETTLED: (&str, u16, &str) = ("POST /rest/v1/rpc/google_waits", 200, "false");
const WAITS: (&str, u16, &str) = ("POST /rest/v1/rpc/google_waits", 200, "true");
const NO_PASSWORD: (&str, u16, &str) = ("POST /rest/v1/rpc/has_password", 200, "false");
const AGREED: (&str, u16, &str) = ("PUT /auth/v1/user", 200, "{}");
const GOOGLE: &str = "role:button[Tiếp tục với Google]";
const CONFIRM: &str = "role:button[Xác nhận bằng Google]";
const CONFIRMED: &str = "Đã xác nhận. Bạn có vài phút để làm tiếp.";

fn against(storage: Arc<MemoryStorage>, routes: &[(&str, u16, &str)]) -> (Headless, Arc<StubNetwork>) {
    let routes = routes.iter().map(|(route, status, body)| on_server(route, answer(*status, body)));
    let network = Arc::new(StubNetwork::new(routes));
    (launch_against(Os::Android, storage, network.clone(), None), network)
}

fn body(network: &StubNetwork, path: &str) -> Option<String> {
    let requests = network.requests();
    let request = requests.iter().rfind(|request| request.method != "GET" && request.url.ends_with(path))?;
    match &request.body {
        HttpBody::Bytes(bytes) => Some(String::from_utf8_lossy(bytes).into_owned()),
        _ => None,
    }
}

/// Presses a button that leads to Google; the address it opened.
fn leave(app: &mut Headless, button: &str) -> Result<String, String> {
    app.wait_for(button)?;
    app.press(button)?;
    let until = std::time::Instant::now() + SOON;
    loop {
        if let Some(page) = app.screen().opened_urls().last().cloned() {
            return Ok(page);
        }
        if std::time::Instant::now() > until {
            return Err("nothing opened".to_owned());
        }
        app.settle();
    }
}

#[test]
fn an_account_is_made_with_google_and_a_username() -> Result<(), String> {
    let named = ("POST /rest/v1/rpc/finish_sign_up", 204, "");
    let (mut app, network) = against(MemoryStorage::new(None), &[OFFERED, LET_IN, SETTLED, NEW, AGREED, named, LIST, FRIENDS]);
    let page = leave(&mut app, GOOGLE)?;
    assert!(page.starts_with(&format!("{SERVER}/auth/v1/authorize?provider=google&redirect_to=chatwave%3A%2F%2Fauth&")));
    assert!(page.contains("&code_challenge_method=s256") && page.contains("&prompt=select_account"), "{page}");
    app.open_with_url("chatwave://auth?code=abc-1")?;
    app.wait_for("text:Chọn tên của bạn")?;
    let exchanged = body(&network, "/token?grant_type=pkce").unwrap();
    assert!(exchanged.contains(r#""auth_code":"abc-1""#), "{exchanged}");
    // The secret itself never was in the address.
    let secret = exchanged.split(r#""code_verifier":""#).nth(1).and_then(|rest| rest.split('"').next()).unwrap();
    assert!(secret.len() == 64 && !page.contains(secret));
    // One press: both names are there.
    agree(&mut app)?;
    app.press("role:button[Vào Wave]")?;
    app.wait_for("Chào bạn")?;
    let names = body(&network, "/finish_sign_up").unwrap();
    assert!(names.contains(r#""p_username":"nguyenvana""#) && names.contains("Nguyễn Văn A"), "{names}");
    Ok(())
}

#[test]
fn a_known_account_goes_straight_in() -> Result<(), String> {
    let (mut app, _) = against(MemoryStorage::new(None), &[OFFERED, LET_IN, SETTLED, ME, LIST, FRIENDS]);
    leave(&mut app, GOOGLE)?;
    app.open_with_url("chatwave://auth?code=abc")?;
    app.wait_for("Chào bạn")
}

#[test]
fn an_account_from_before_google_stays_as_it_is_with_its_password() -> Result<(), String> {
    let wrong = ("POST /rest/v1/rpc/settle_google", 200, "false");
    let (mut app, network) = against(MemoryStorage::new(None), &[OFFERED, LET_IN, WAITS, wrong, ME, LIST, FRIENDS]);
    leave(&mut app, GOOGLE)?;
    app.open_with_url("chatwave://auth?code=abc")?;
    app.wait_for("text:Email này đã có tài khoản")?;
    app.type_text("text:Mật khẩu", "sai-roi-1")?;
    app.press("role:button[Vào Wave]")?;
    app.wait_for("Mật khẩu không đúng.")?;
    assert!(body(&network, "/settle_google").unwrap().contains(r#""p_password":"sai-roi-1""#));
    // Not signed in by the wrong one.
    app.wait_for("text:Email này đã có tài khoản")?;

    let right = ("POST /rest/v1/rpc/settle_google", 200, "true");
    let (mut app, _) = against(MemoryStorage::new(None), &[OFFERED, LET_IN, WAITS, right, ME, LIST, FRIENDS]);
    leave(&mut app, GOOGLE)?;
    app.open_with_url("chatwave://auth?code=abc")?;
    app.wait_for("text:Email này đã có tài khoản")?;
    app.type_text("text:Mật khẩu", "matkhau123")?;
    app.press("role:button[Vào Wave]")?;
    app.wait_for("Chào bạn")
}

#[test]
fn without_the_password_the_others_are_signed_out_once_the_user_agrees() -> Result<(), String> {
    let settled = ("POST /rest/v1/rpc/settle_google", 200, "true");
    let (mut app, network) = against(MemoryStorage::new(None), &[OFFERED, LET_IN, WAITS, settled, ME, LIST, FRIENDS]);
    leave(&mut app, GOOGLE)?;
    app.open_with_url("chatwave://auth?code=abc")?;
    app.wait_for("text:Email này đã có tài khoản")?;
    choose(&mut app, "Hủy");
    app.press("role:button[Tôi không biết mật khẩu]")?;
    for _ in 0..10 {
        app.settle();
    }
    assert_eq!(body(&network, "/settle_google"), None);
    choose(&mut app, "Tiếp tục");
    app.press("role:button[Tôi không biết mật khẩu]")?;
    app.wait_for("Chào bạn")?;
    assert_eq!(body(&network, "/settle_google").unwrap(), r#"{"p_password":null}"#);
    Ok(())
}

#[test]
fn an_account_nobody_settled_is_left_alone() -> Result<(), String> {
    let many = ("POST /rest/v1/rpc/settle_google", 400, r#"{"code":"CW023"}"#);
    let (mut app, network) = against(MemoryStorage::new(None), &[OFFERED, LET_IN, WAITS, many, LOGOUT]);
    leave(&mut app, GOOGLE)?;
    app.open_with_url("chatwave://auth?code=abc")?;
    app.wait_for("text:Email này đã có tài khoản")?;
    app.type_text("text:Mật khẩu", "matkhau123")?;
    app.press("role:button[Vào Wave]")?;
    app.wait_for("Bạn đã nhập sai quá nhiều lần. Chọn “Tôi không biết mật khẩu”.")?;
    app.press("role:button[Quay lại]")?;
    app.wait_for(GOOGLE)?;
    let until = std::time::Instant::now() + SOON;
    while body(&network, "/logout?scope=local").is_none() {
        assert!(std::time::Instant::now() < until, "the session stays");
        app.settle();
    }
    Ok(())
}

#[test]
fn a_username_that_is_taken_is_asked_for_again() -> Result<(), String> {
    let taken = ("POST /rest/v1/rpc/finish_sign_up", 400, r#"{"code":"CW017"}"#);
    let (mut app, network) = against(MemoryStorage::new(None), &[OFFERED, LET_IN, SETTLED, NEW, AGREED, taken, LOGOUT]);
    leave(&mut app, GOOGLE)?;
    app.open_with_url("chatwave://auth?code=abc")?;
    agree(&mut app)?;
    app.press("role:button[Vào Wave]")?;
    app.wait_for("Tên người dùng đã có người dùng. Chọn tên khác.")?;
    // Going back leaves no session behind.
    app.press("role:button[Quay lại]")?;
    app.wait_for(GOOGLE)?;
    let until = std::time::Instant::now() + SOON;
    while body(&network, "/logout?scope=local").is_none() {
        assert!(std::time::Instant::now() < until, "the session stays");
        app.settle();
    }
    Ok(())
}

#[test]
fn the_app_may_have_been_ended_meanwhile() -> Result<(), String> {
    let kept = MemoryStorage::new([("google".to_owned(), "a-secret".to_owned())]);
    let (mut app, network) = against(kept, &[OFFERED, LET_IN, SETTLED, ME, LIST, FRIENDS]);
    app.open_with_url("chatwave://auth?code=abc")?;
    app.wait_for("Chào bạn")?;
    assert!(body(&network, "/token?grant_type=pkce").unwrap().contains("a-secret"));
    Ok(())
}

#[test]
fn a_link_nobody_asked_for_does_nothing() -> Result<(), String> {
    let (mut app, network) = against(MemoryStorage::new(None), &[OFFERED, LET_IN, ME, LIST, FRIENDS]);
    app.wait_for(GOOGLE)?;
    app.open_with_url("chatwave://auth?code=of-somebody-else")?;
    for _ in 0..20 {
        app.settle();
    }
    app.wait_for("role:button[Đăng nhập]")?;
    assert_eq!(body(&network, "/token?grant_type=pkce"), None);
    Ok(())
}

#[test]
fn what_went_wrong_at_google_is_said() -> Result<(), String> {
    let refused = ("POST /auth/v1/token?grant_type=pkce", 400, r#"{"error_code":"bad_code_verifier"}"#);
    let (mut app, _) = against(MemoryStorage::new(None), &[OFFERED, refused]);
    leave(&mut app, GOOGLE)?;
    // These two are as the server writes them.
    app.open_with_url("chatwave://auth?error=access_denied&error_description=no#error=access_denied&error_description=no&sb=")?;
    app.wait_for("Bạn chưa cho phép đăng nhập bằng Google.")?;
    app.press(GOOGLE)?;
    app.open_with_url("chatwave://auth?error=server_error&error_code=unexpected_failure&error_description=Unable+to+exchange+external+code%3A+nons#error=server_error&error_code=unexpected_failure&sb=")?;
    app.wait_for("Đăng nhập bằng Google không thành công. Thử lại.")?;
    app.press(GOOGLE)?;
    app.open_with_url("chatwave://auth?code=abc")?;
    app.wait_for("Đăng nhập bằng Google không thành công. Thử lại.")?;
    app.press(GOOGLE)?;
    app.open_with_url("chatwave://auth#error=access_denied&error_code=user_banned")?;
    app.wait_for("Tài khoản này đã bị khóa.")
}

#[test]
fn a_server_without_google_does_not_offer_it() -> Result<(), String> {
    let off = ("GET /auth/v1/settings", 200, r#"{"external":{"google":false}}"#);
    let mut app = start(false, &[off]);
    app.wait_for("role:button[Đăng nhập]")?;
    for _ in 0..20 {
        app.settle();
    }
    assert!(app.press(GOOGLE).is_err());
    Ok(())
}

#[test]
fn a_group_link_from_before_signing_in_waits() -> Result<(), String> {
    let group = r#"{"conversation_id":"g9","title":"Nhóm Leo Núi","description":"","avatar_path":null,"member_count":12,"joined":false,"approval":false,"requested":false}"#;
    let seen = ("POST /rest/v1/rpc/see_group_invite", 200, group);
    let (mut app, _) = against(MemoryStorage::new(None), &[OFFERED, LET_IN, SETTLED, ME, LIST, FRIENDS, seen]);
    app.open_with_url("chatwave://join/abcdefghijklmnopqrst-_")?;
    leave(&mut app, GOOGLE)?;
    app.open_with_url("chatwave://auth?code=abc")?;
    app.wait_for("text:Nhóm Leo Núi")
}

#[test]
fn a_password_is_made_after_google_confirms() -> Result<(), String> {
    let (mut app, network) = against(
        signed_in(),
        &[LIST, FRIENDS, ME, EMAIL, LOGOUT, NO_PASSWORD, LET_IN, ("PUT /auth/v1/user", 200, "{}")],
    );
    open_tab(&mut app, ACCOUNT)?;
    app.press("role:button[Tài khoản]")?;
    app.wait_for("text:a@b.vn")?;
    let page = leave(&mut app, CONFIRM)?;
    assert!(page.contains("&login_hint=a%40b.vn"), "{page}");
    app.type_text("text:Mật khẩu mới", "matkhaumoi1")?;
    // Nothing without Google's word.
    let _ = app.press("role:button[Tạo mật khẩu]");
    app.open_with_url("chatwave://auth?code=abc")?;
    app.wait_for(CONFIRMED)?;
    assert_eq!(network.requests().iter().filter(|request| request.method == "PUT").count(), 0);
    app.press("role:button[Tạo mật khẩu]")?;
    app.wait_for("Đã lưu mật khẩu mới.")?;
    // From now on the password is asked for.
    app.wait_for("text:Mật khẩu hiện tại")
}

#[test]
fn another_google_account_confirms_nothing() -> Result<(), String> {
    let other = (LET_IN.0, 200, r#"{"access_token":"x","refresh_token":"r","expires_in":3600,"user":{"id":"other"}}"#);
    let (mut app, _) = against(signed_in(), &[LIST, FRIENDS, ME, EMAIL, LOGOUT, NO_PASSWORD, other]);
    open_tab(&mut app, ACCOUNT)?;
    app.press("role:button[Tài khoản]")?;
    leave(&mut app, CONFIRM)?;
    app.open_with_url("chatwave://auth?code=abc")?;
    app.wait_for("Đó là tài khoản Google khác. Chọn đúng tài khoản bạn đang dùng.")?;
    app.wait_for(CONFIRM)
}

#[test]
fn an_account_of_googles_can_be_deleted() -> Result<(), String> {
    let (mut app, network) = against(
        signed_in(),
        &[
            LIST, FRIENDS, ME, EMAIL, LOGOUT, NO_PASSWORD, LET_IN,
            ("POST /rest/v1/rpc/my_files", 200, "[]"),
            ("POST /rest/v1/rpc/my_sticker_files", 200, "[]"),
            ("POST /rest/v1/rpc/delete_account", 204, ""),
        ],
    );
    open_tab(&mut app, ACCOUNT)?;
    app.press("role:button[Tài khoản]")?;
    leave(&mut app, CONFIRM)?;
    app.open_with_url("chatwave://auth?code=abc")?;
    app.wait_for(CONFIRMED)?;
    app.wait_for("text:Hồ sơ, bạn bè và mọi tin nhắn bạn đã gửi sẽ bị xóa với tất cả mọi người.")?;
    choose(&mut app, "Xóa tài khoản");
    app.press("role:button[Xóa tài khoản]")?;
    app.wait_for("role:button[Đăng nhập]")?;
    assert!(body(&network, "/delete_account").is_some());
    Ok(())
}
