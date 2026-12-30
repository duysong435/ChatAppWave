//! Finding people nearby.

use super::*;
use crate::nearby::NO_PLACE;

const HIDDEN: (&str, u16, &str) = ("POST /rest/v1/rpc/nearby_left", 200, "null");
const LOOK: &str = "POST /rest/v1/rpc/look_around";
const AROUND: &str = r#"[{"id":"u9","username":"hoa","display_name":"Hoa Trần","avatar_path":null,"km":2},{"id":"u2","username":"lan","display_name":"Lan","avatar_path":null,"km":7}]"#;

fn against(routes: &[(&str, u16, &str)]) -> (Headless, Arc<StubNetwork>) {
    over(signed_in(), routes)
}

fn over(storage: Arc<MemoryStorage>, routes: &[(&str, u16, &str)]) -> (Headless, Arc<StubNetwork>) {
    let routes = routes.iter().map(|(route, status, body)| on_server(route, answer(*status, body)));
    let network = Arc::new(StubNetwork::new(routes));
    (launch_against(Os::Android, storage, network.clone(), None), network)
}

fn open_page(app: &mut Headless) -> Result<(), String> {
    open_tab(app, FRIENDS_TAB)?;
    app.press("role:button[Tìm quanh đây]")?;
    app.wait_for("Wave chỉ gửi vị trí gần đúng, lệch khoảng 1 km, và xóa sau 1 giờ. Không ai thấy vị trí của bạn trên bản đồ.")
}

/// What was sent to the server's function of this name, each time.
fn sent(network: &StubNetwork, name: &str) -> Vec<String> {
    let requests = network.requests();
    let to = requests.iter().filter(|request| request.url.ends_with(&format!("/rpc/{name}")));
    to.map(|request| match &request.body {
        HttpBody::Bytes(bytes) => String::from_utf8_lossy(bytes).into_owned(),
        _ => String::new(),
    })
    .collect()
}

#[test]
fn people_nearby_are_found_from_a_rough_place_only() -> Result<(), String> {
    let (mut app, network) = against(&[LIST, FRIENDS, HIDDEN, (LOOK, 200, AROUND), ("POST /rest/v1/rpc/add_friend", 204, ""), ("POST /rest/v1/rpc/leave_nearby", 204, "")]);
    open_page(&mut app)?;
    // Looking shows the user to others: opening the page must not do it.
    assert!(sent(&network, "look_around").is_empty());
    app.press("role:button[Tìm quanh đây]")?;
    app.wait_for("text:Hoa Trần")?;
    app.wait_for("text:trong khoảng 2 km · @hoa")?;
    app.wait_for("text:cách khoảng 7 km · @lan")?;
    app.wait_for("Người quanh đây còn thấy bạn trong 60 phút.")?;
    assert_eq!(sent(&network, "look_around"), [r#"{"p_lat":10.78,"p_lon":106.7}"#]);
    // A friend is written to, another is asked.
    app.wait_for("role:button[Nhắn tin]")?;
    app.press("role:button[Kết bạn]")?;
    app.press("role:button[Ẩn tôi]")?;
    app.wait_for_gone("text:Hoa Trần", SOON)?;
    app.wait_for("role:button[Tìm quanh đây]")?;
    assert_eq!(sent(&network, "leave_nearby").len(), 1);
    Ok(())
}

#[test]
fn who_is_still_seen_is_told_so() -> Result<(), String> {
    let (mut app, network) = against(&[LIST, FRIENDS, ("POST /rest/v1/rpc/nearby_left", 200, "1500"), ("POST /rest/v1/rpc/people_nearby", 200, "[]")]);
    open_tab(&mut app, FRIENDS_TAB)?;
    app.press("role:button[Tìm quanh đây]")?;
    app.wait_for("Người quanh đây còn thấy bạn trong 25 phút.")?;
    app.wait_for("Chưa có ai trong 20 km. Người khác chỉ hiện ra khi họ cũng đang tìm quanh đây.")?;
    app.wait_for("role:button[Ẩn tôi]")?;
    assert!(sent(&network, "look_around").is_empty());
    Ok(())
}

#[test]
fn without_a_place_nothing_is_sent() -> Result<(), String> {
    for (why, said) in [
        ("by user", "Bạn chưa cho phép dùng vị trí."),
        ("for good", "role:button[Mở cài đặt máy]"),
        ("off", "Vị trí trên máy đang tắt. Bật lên rồi thử lại."),
        ("not found", "Máy chưa biết đang ở đâu. Thử lại sau ít phút."),
    ] {
        let kept = [("session", SESSION), (NO_PLACE, why)].map(|(key, value)| (key.to_owned(), value.to_owned()));
        let (mut app, network) = over(MemoryStorage::new(kept), &[LIST, FRIENDS, HIDDEN, (LOOK, 200, AROUND)]);
        open_page(&mut app)?;
        app.press("role:button[Tìm quanh đây]")?;
        app.wait_for(said)?;
        assert!(sent(&network, "look_around").is_empty(), "{why}");
    }
    Ok(())
}

#[test]
fn looking_around_too_often_is_refused() -> Result<(), String> {
    let (mut app, _) = against(&[LIST, FRIENDS, HIDDEN, (LOOK, 400, r#"{"code":"CW018"}"#)]);
    open_page(&mut app)?;
    app.press("role:button[Tìm quanh đây]")?;
    app.wait_for("Bạn đã tìm quanh đây quá nhiều lần hôm nay. Thử lại vào ngày mai.")
}

#[test]
fn signing_out_hides_the_user() -> Result<(), String> {
    let (mut app, network) = against(&[LIST, FRIENDS, ME, ("POST /rest/v1/rpc/leave_nearby", 204, ""), ("POST /auth/v1/logout*", 204, "")]);
    open_tab(&mut app, ACCOUNT)?;
    choose(&mut app, "Đăng xuất");
    app.press("role:button[Đăng xuất]")?;
    app.wait_for("text:Mật khẩu")?;
    assert_eq!(sent(&network, "leave_nearby").len(), 1);
    Ok(())
}
