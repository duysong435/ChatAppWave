//! Pictures that are seen once.

use super::{
    strangers::{against, sent},
    *,
};

fn picture(sender: &str, opened: bool) -> String {
    let more = format!(
        r#","once":true,"opened":{opened},"attachment":{{"kind":"image","path":"c1/m1","name":"a.jpg","size":9,"mime":"image/jpeg","width":4,"height":3}}"#
    );
    history(&[message("m1", 1, sender, "", &in_seconds(-60), &more)])
}

#[test]
fn a_picture_is_seen_once() -> Result<(), String> {
    let rows = picture("u2", false);
    let (mut app, network) = against(&[
        LIST, FRIENDS, READ,
        ("GET /rest/v1/messages*", 200, &rows),
        ("POST /rest/v1/rpc/open_once", 204, ""),
        ("GET /storage/v1/object/authenticated/chat-media/c1/m1", 200, "picture"),
    ]);
    app.wait_for("Lan")?;
    app.press("Lan")?;
    app.wait_for("text:Chạm để xem")?;
    app.settle();
    assert!(!network.requests().iter().any(|request| request.url.contains("chat-media")), "not before it is opened");
    app.long_press("text:Ảnh xem một lần")?;
    app.wait_for("role:button[Trả lời]")?;
    assert!(!app.shows("Chuyển tiếp") && !app.shows("Lưu lại"));
    app.back()?;
    app.wait_for_gone("role:button[Trả lời]", SOON)?;
    app.press("text:Chạm để xem")?;
    app.wait_until("it is opened", SOON, |_| !sent(&network, "open_once").is_empty())?;
    app.wait_until("it is fetched", SOON, |_| network.requests().iter().any(|request| request.url.contains("chat-media")))?;
    app.back()?;
    app.wait_for("text:Đã xem")?;
    app.press("text:Đã xem")?;
    app.settle();
    assert_eq!(sent(&network, "open_once").len(), 1);
    Ok(())
}

#[test]
fn one_seen_on_another_device_is_not_seen_again() -> Result<(), String> {
    let rows = picture("u2", false);
    let seen = r#"{"code":"CW034","message":"seen already"}"#;
    let mut app = start(true, &[LIST, FRIENDS, READ, ("GET /rest/v1/messages*", 200, &rows), ("POST /rest/v1/rpc/open_once", 400, seen)]);
    app.wait_for("Lan")?;
    app.press("Lan")?;
    app.press("text:Chạm để xem")?;
    app.wait_for("text:Bạn đã xem ảnh này rồi.")
}

#[test]
fn a_picture_is_sent_to_be_seen_once() -> Result<(), String> {
    let folder = Folder::new();
    let routes = [LIST, FRIENDS, READ, HISTORY, ("POST /storage/v1/object/chat-media/*", 200, "{}")];
    let routes = routes.map(|(route, status, body)| on_server(route, answer(status, body)));
    let network = Arc::new(StubNetwork::new(routes));
    let mut app = launch_against(Os::Android, signed_in(), network.clone(), Some(&folder));
    open_lan(&mut app)?;
    app.press("role:button[Gửi ảnh, video hoặc file]")?;
    app.press("role:button[Ảnh a01.jpg]")?;
    app.press("role:button[Xem một lần]")?;
    app.press("role:button[Gửi 1]")?;
    app.wait_for("text:Chưa xem")?;
    app.wait_until("it is sent", SOON, |_| !sent(&network, "send_message").is_empty())?;
    assert_eq!(sent(&network, "send_message")[0]["p_once"], true);
    Ok(())
}
