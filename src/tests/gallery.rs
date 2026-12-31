//! The device's pictures and videos under the message field.

use super::{strangers::sent, *};
const PLUS: &str = "role:button[Gửi ảnh, video hoặc file]";
const TAKEN: (&str, u16, &str) = ("POST /rest/v1/rpc/send_message", 200, r#"{"id":"x","seq":2,"conversation_id":"c1","sender_id":"me","body":"ok","created_at":"2026-12-28T10:01:00+00:00"}"#);
const STORED: (&str, u16, &str) = ("POST /storage/v1/object/chat-media/*", 200, "{}");

fn open(folder: &Folder) -> (Headless, Arc<StubNetwork>) {
    let routes = [LIST, FRIENDS, READ, HISTORY, STORED, TAKEN].map(|(route, status, body)| on_server(route, answer(status, body)));
    let network = Arc::new(StubNetwork::new(routes));
    let app = launch_against(Os::Android, signed_in(), network.clone(), Some(folder));
    (app, network)
}

fn waits(app: &mut Headless, network: &StubNetwork, count: usize) -> Result<Vec<serde_json::Value>, String> {
    app.wait_until("they are sent", SOON, |_| sent(network, "send_message").len() >= count)?;
    Ok(sent(network, "send_message"))
}

#[test]
fn chosen_pictures_are_an_album_and_a_video_comes_after() -> Result<(), String> {
    let folder = Folder::new();
    let (mut app, network) = open(&folder);
    open_lan(&mut app)?;
    app.press(PLUS)?;
    app.press("role:button[Ảnh a02.jpg]")?;
    app.press("role:button[Video bien.mp4, 0:12]")?;
    app.press("role:button[Ảnh a01.jpg]")?;
    app.wait_for("role:button[Ảnh a02.jpg, đang chọn]")?;
    app.press("role:button[Gửi 3]")?;
    let messages = waits(&mut app, &network, 3)?;
    let names: Vec<_> = messages.iter().map(|m| m["p_attachment"]["name"].as_str().unwrap_or_default().to_owned()).collect();
    assert_eq!(names, ["a02.jpg", "a01.jpg", "bien.mp4"]);
    assert!(messages[0]["p_album"].is_string());
    assert_eq!(messages[0]["p_album"], messages[1]["p_album"]);
    assert!(messages[2]["p_album"].is_null());
    assert_eq!(messages[2]["p_attachment"]["kind"], "file");
    // The tray goes away, and nothing stays chosen.
    assert_eq!(app.screen().count("role:button[Ảnh a03.jpg]")?, 0);
    assert!(!app.shows("Đã chọn 3 ảnh, video"));
    Ok(())
}

#[test]
fn words_go_with_the_pictures() -> Result<(), String> {
    let folder = Folder::new();
    let (mut app, network) = open(&folder);
    open_lan(&mut app)?;
    app.press(PLUS)?;
    app.press("role:button[Ảnh a01.jpg]")?;
    // The keyboard takes the tray's place; what is chosen waits over the field.
    app.type_text("text:Nhắn tin", "Biển đây")?;
    app.wait_for("text:Đã chọn 1 ảnh, video")?;
    assert_eq!(app.screen().count("role:button[Ảnh a02.jpg]")?, 0);
    app.press("role:button[Gửi]")?;
    let messages = waits(&mut app, &network, 2)?;
    assert_eq!(messages[0]["p_attachment"]["name"], "a01.jpg");
    assert_eq!(messages[1]["p_body"], "Biển đây");
    app.wait_for("text:Nhắn tin")
}

#[test]
fn ten_are_the_most_and_all_can_be_given_up() -> Result<(), String> {
    let folder = Folder::new();
    let (mut app, network) = open(&folder);
    open_lan(&mut app)?;
    app.press(PLUS)?;
    app.press("role:button[Mở rộng khay ảnh]")?;
    app.wait_for("role:button[Thu nhỏ khay ảnh]")?;
    for at in 1..=11 {
        app.press(&format!("role:button[Ảnh a{at:02}.jpg]"))?;
    }
    app.wait_for("role:button[Gửi 10 (tối đa)]")?;
    // Not chosen: its name does not say so.
    assert_eq!(app.screen().count("role:button[Ảnh a11.jpg]")?, 1);
    // Back draws it down, then closes it, and stays in the chat.
    app.back()?;
    app.wait_for("role:button[Mở rộng khay ảnh]")?;
    app.back()?;
    app.wait_for("text:Đã chọn 10 ảnh, video")?;
    app.press("role:button[Bỏ chọn ảnh]")?;
    app.wait_for_gone("text:Đã chọn 10 ảnh, video", SOON)?;
    app.wait_for("Khỏe không?")?;
    assert!(sent(&network, "send_message").is_empty());
    Ok(())
}

#[test]
fn the_tray_follows_the_finger() -> Result<(), String> {
    let folder = Folder::new();
    let (mut app, _) = open(&folder);
    open_lan(&mut app)?;
    app.press(PLUS)?;
    app.wait_for("role:button[Mở rộng khay ảnh]")?;
    app.settle();
    app.drag("role:button[Mở rộng khay ảnh]", point(px(0.0), px(-300.0)), DragOptions::default())?;
    app.wait_for("role:button[Thu nhỏ khay ảnh]")?;
    app.settle();
    app.drag("role:button[Thu nhỏ khay ảnh]", point(px(0.0), px(300.0)), DragOptions::default())?;
    app.wait_for("role:button[Mở rộng khay ảnh]")
}

#[test]
fn without_leave_the_systems_chooser_is_there() -> Result<(), String> {
    let folder = Folder::new();
    let answer = |what: &str| std::fs::write(folder.0.join("gallery-answer"), what).unwrap();
    answer("no");
    let (mut app, network) = open(&folder);
    open_lan(&mut app)?;
    app.press(PLUS)?;
    app.wait_for("role:button[Cho phép]")?;
    app.press("role:button[Chọn ảnh]")?;
    let messages = waits(&mut app, &network, 1)?;
    assert_eq!(messages[0]["p_attachment"]["name"], "a.jpg");
    // The user thinks again.
    app.press(PLUS)?;
    answer("some");
    app.press("role:button[Cho phép]")?;
    app.wait_for("role:button[Ảnh a01.jpg]")?;
    app.wait_for("role:button[Chọn thêm]")
}

#[test]
fn small_pictures_go_with_the_account() -> Result<(), String> {
    let folder = Folder::new();
    let (mut app, _) = open(&folder);
    let small = folder.0.join("gallery");
    open_lan(&mut app)?;
    app.press(PLUS)?;
    app.wait_until("a small picture is made", SOON, |_| small.join("1.jpg").exists())?;
    app.back()?;
    app.back()?;
    choose(&mut app, "Đăng xuất");
    open_tab(&mut app, ACCOUNT)?;
    app.press("role:button[Đăng xuất]")?;
    app.wait_for("role:button[Đăng nhập]")?;
    assert!(!small.exists());
    Ok(())
}
