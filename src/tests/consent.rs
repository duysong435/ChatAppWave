//! Agreeing to the privacy policy when an account is made, and reading it.

use super::*;

const TOKEN: &str = r#"{"access_token":"t","refresh_token":"r","expires_in":3600,"user":{"id":"me"}}"#;
const POLICY: &str = "https://duysong435.github.io/ChatAppWave/privacy.html";

fn against(storage: Arc<MemoryStorage>, routes: &[(&str, u16, &str)]) -> (Headless, Arc<StubNetwork>) {
    let routes = routes.iter().map(|(route, status, body)| on_server(route, answer(*status, body)));
    let network = Arc::new(StubNetwork::new(routes));
    (launch_against(Os::Android, storage, network.clone(), None), network)
}

fn sign_ups(network: &StubNetwork) -> Vec<String> {
    let sent = network.requests().into_iter().filter(|request| request.url.ends_with("/signup"));
    sent.filter_map(|request| match request.body {
        HttpBody::Bytes(bytes) => Some(String::from_utf8_lossy(&bytes).into_owned()),
        _ => None,
    })
    .collect()
}

#[test]
fn no_account_is_made_until_the_user_agrees() -> Result<(), String> {
    let (mut app, network) = against(MemoryStorage::new(None), &[("POST /auth/v1/signup", 200, TOKEN), LIST, FRIENDS]);
    app.press("Chưa có tài khoản")?;
    app.type_text("text:Email hoặc số điện thoại", "a@b.vn")?;
    app.type_text("text:Tên hiển thị (ví dụ: Nguyễn Văn A)", "Nguyễn Văn A")?;
    app.type_text("text:Mật khẩu", "matkhau123")?;
    app.press("role:button[Tạo tài khoản]")?;
    app.wait_for("Đánh dấu ô đồng ý ở trên để tiếp tục.")?;
    // Ticked and taken back is not agreed either.
    agree(&mut app)?;
    agree(&mut app)?;
    app.press("role:button[Tạo tài khoản]")?;
    app.wait_for("Đánh dấu ô đồng ý ở trên để tiếp tục.")?;
    assert!(sign_ups(&network).is_empty());
    agree(&mut app)?;
    assert!(!app.shows("Đánh dấu ô đồng ý ở trên để tiếp tục."));
    app.press("role:button[Tạo tài khoản]")?;
    app.wait_for("Lan")?;
    let sent = sign_ups(&network).concat();
    assert!(sent.contains(r#""agreed_policy":"2027-"#), "{sent}");
    Ok(())
}

#[test]
fn the_policy_opens_before_and_after_signing_in() -> Result<(), String> {
    let (mut app, _) = against(MemoryStorage::new(None), &[]);
    app.press("role:button[Chính sách quyền riêng tư]")?;
    app.settle();
    assert_eq!(app.screen().opened_urls(), [POLICY]);

    let (mut app, _) = against(signed_in(), &[LIST, FRIENDS]);
    app.wait_for("Lan")?;
    open_tab(&mut app, "Tài khoản")?;
    app.press("role:button[Chính sách quyền riêng tư]")?;
    app.settle();
    assert_eq!(app.screen().opened_urls(), [POLICY]);
    Ok(())
}
