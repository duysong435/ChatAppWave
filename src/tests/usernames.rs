//! Usernames: made by the server when somebody signs up, changed in the profile.

use super::*;

const PHONE: (&str, u16, &str) = ("POST /rest/v1/rpc/my_phone", 200, "null");
const SAVED: (&str, u16, &str) = ("PATCH /rest/v1/profiles*", 204, "");

fn against(signed: Arc<MemoryStorage>, routes: &[(&str, u16, &str)]) -> (Headless, Arc<StubNetwork>) {
    let routes = routes.iter().map(|(route, status, body)| on_server(route, answer(*status, body)));
    let network = Arc::new(StubNetwork::new(routes));
    (launch_against(Os::Android, signed, network.clone(), None), network)
}

/// The bodies sent to the address that ends so.
fn sent(network: &StubNetwork, path: &str) -> Vec<String> {
    let requests = network.requests();
    let to = requests.iter().filter(|request| request.url.ends_with(path));
    to.map(|request| match &request.body {
        HttpBody::Bytes(bytes) => String::from_utf8_lossy(bytes).into_owned(),
        _ => String::new(),
    })
    .collect()
}

fn open_profile(app: &mut Headless) -> Result<(), String> {
    open_tab(app, "Tài khoản")?;
    app.press("text:@toi")?;
    app.wait_for("text:Tên người dùng")
}

#[test]
fn signing_up_asks_for_no_username() -> Result<(), String> {
    let token = r#"{"access_token":"t","refresh_token":"r","expires_in":3600,"user":{"id":"me"}}"#;
    let (mut app, network) = against(MemoryStorage::new(None), &[("POST /auth/v1/signup", 200, token), LIST, FRIENDS]);
    app.press("Chưa có tài khoản")?;
    app.wait_for("Tên người dùng được tạo tự động từ tên này. Bạn đổi được sau, trong Hồ sơ.")?;
    app.type_text("text:Email hoặc số điện thoại", "a@b.vn")?;
    app.type_text("text:Tên hiển thị (ví dụ: Nguyễn Văn A)", "Nguyễn Văn A")?;
    app.type_text("text:Mật khẩu", "matkhau123")?;
    agree(&mut app)?;
    app.press("role:button[Tạo tài khoản]")?;
    app.wait_for("Lan")?;
    let made = sent(&network, "/signup").concat();
    assert!(made.contains("Nguyễn Văn A") && !made.contains("username"), "{made}");
    Ok(())
}

#[test]
fn a_username_is_changed_in_the_profile() -> Result<(), String> {
    let set = ("POST /rest/v1/rpc/set_username", 204, "");
    let (mut app, network) = against(signed_in(), &[LIST, FRIENDS, ME, PHONE, SAVED, set]);
    open_profile(&mut app)?;
    app.press("role:button[Lưu]")?;
    app.wait_for("Đã lưu.")?;
    assert!(sent(&network, "/set_username").is_empty(), "it is the same");
    app.type_text("text:toi", "_A1")?;
    app.press("role:button[Lưu]")?;
    app.wait_for("Đã lưu.")?;
    assert_eq!(sent(&network, "/set_username"), [r#"{"p_username":"toi_a1"}"#]);
    Ok(())
}

#[test]
fn a_username_that_cannot_be_is_said() -> Result<(), String> {
    let taken = ("POST /rest/v1/rpc/set_username", 400, r#"{"code":"CW017"}"#);
    let (mut app, network) = against(signed_in(), &[LIST, FRIENDS, ME, PHONE, SAVED, taken]);
    open_profile(&mut app)?;
    app.type_text("text:toi", " x")?;
    app.press("role:button[Lưu]")?;
    app.wait_for("text:Tên người dùng: 3-20 ký tự, chỉ gồm a-z, 0-9 và _.")?;
    assert!(sent(&network, "/set_username").is_empty());
    app.clear("text:toi x")?;
    app.type_text("text:Tên người dùng", "lan")?;
    app.press("role:button[Lưu]")?;
    app.wait_for("Tên người dùng đã có người dùng. Chọn tên khác.")
}
