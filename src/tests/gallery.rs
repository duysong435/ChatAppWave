//! The device's pictures and videos under the message field.

use nsh_core::platform::Lifecycle;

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
fn until_there_is_leave_each_opening_asks_for_it() -> Result<(), String> {
    let folder = Folder::new();
    let answer = |what: &str| std::fs::write(folder.0.join("gallery-answer"), what).unwrap();
    answer("no");
    let (mut app, _) = open(&folder);
    open_lan(&mut app)?;
    app.press(PLUS)?;
    app.wait_for("role:button[Cho phép]")?;
    answer("some");
    // Coming back to the app is no opening: the system's question would never end.
    for lifecycle in [Lifecycle::Background, Lifecycle::Active] {
        app.set_environment("lifecycle", |environment| environment.lifecycle = lifecycle)?;
    }
    app.settle();
    app.wait_for("role:button[Cho phép]")?;
    app.back()?;
    app.wait_for_gone("role:button[Cho phép]", SOON)?;
    app.press(PLUS)?;
    app.wait_for("role:button[Ảnh a01.jpg]")
}

#[test]
fn where_the_system_asks_no_more_each_opening_says_how_to_allow_it() -> Result<(), String> {
    let folder = Folder::new();
    std::fs::write(folder.0.join("gallery-answer"), "no").unwrap();
    let (mut app, _) = open(&folder);
    app.answer_dialogs_myself();
    open_lan(&mut app)?;
    app.press(PLUS)?;
    app.wait_for("role:button[Cho phép]")?;
    app.settle();
    assert!(app.pending_dialog().is_none(), "the system has just asked");
    std::fs::write(folder.0.join("asks-no-more"), "").unwrap();
    for _ in 0..2 {
        app.back()?;
        app.wait_for_gone("role:button[Cho phép]", SOON)?;
        app.press(PLUS)?;
        let asked = dialog(&mut app)?;
        assert!(asked.contains("Cho phép Wave xem ảnh và video?") && asked.contains("Mở cài đặt"), "{asked}");
        app.answer_dialog(DialogAnswer::Press("Để sau".to_owned()))?;
    }
    Ok(())
}

#[test]
fn leave_given_in_an_earlier_run_is_not_asked_for_again() -> Result<(), String> {
    let folder = Folder::new();
    std::fs::write(folder.0.join("gallery-answer"), "kept").unwrap();
    let (mut app, _) = open(&folder);
    open_lan(&mut app)?;
    app.press(PLUS)?;
    app.wait_for("role:button[Ảnh a01.jpg]")?;
    app.wait_for("role:button[Chọn thêm]")
}

#[test]
fn chosen_pictures_go_without_a_notification_too() -> Result<(), String> {
    let folder = Folder::new();
    let (mut app, network) = open(&folder);
    open_lan(&mut app)?;
    app.press(PLUS)?;
    app.press("role:button[Ảnh a01.jpg]")?;
    app.type_text("text:Nhắn tin", "Biển đây")?;
    choose(&mut app, "Gửi không thông báo");
    app.long_press("role:button[Gửi]")?;
    let messages = waits(&mut app, &network, 2)?;
    assert_eq!(messages[0]["p_attachment"]["name"], "a01.jpg");
    assert_eq!(messages[1]["p_body"], "Biển đây");
    assert!(messages.iter().all(|message| message["p_silent"] == true), "{messages:?}");
    assert_eq!(app.screen().count("text:Đã chọn 1 ảnh, video")?, 0);
    Ok(())
}

#[test]
fn a_small_picture_that_failed_is_made_later() -> Result<(), String> {
    let folder = Folder::new();
    let broken = folder.0.join("gallery-broken");
    std::fs::write(&broken, "").unwrap();
    let (mut app, _) = open(&folder);
    open_lan(&mut app)?;
    app.press(PLUS)?;
    app.wait_for("role:button[Ảnh a01.jpg]")?;
    app.settle();
    let small = folder.0.join("gallery").join("1.jpg");
    assert!(!small.exists());
    std::fs::remove_file(broken).unwrap();
    app.press(PLUS)?;
    app.press(PLUS)?;
    app.wait_until("the small picture is made", SOON, |_| small.exists())
}

/// A slow group, where the user may lead or not, and what is sent of a picture and words.
fn in_a_slow_group(leads: bool) -> Result<(Headless, Vec<serde_json::Value>), String> {
    let folder = Folder::new();
    let people = format!(r#"[{{"is_owner":{leads},"group":{{"slow_seconds":60}},"tag":null,"profile":{{"id":"me","username":"toi","display_name":"Tôi"}}}}]"#);
    let list = if leads { CONVERSATIONS.to_owned() } else { as_member(r#""members_write":true"#) };
    let routes = [
        ("POST /rest/v1/rpc/list_conversations", 200, &*list), FRIENDS, READ, HISTORY, STORED, TAKEN,
        ("GET /rest/v1/conversation_members*", 200, &people),
    ];
    let network = Arc::new(StubNetwork::new(routes.map(|(route, status, body)| on_server(route, answer(status, body)))));
    let mut app = launch_against(Os::Android, signed_in(), network.clone(), Some(&folder));
    open_group(&mut app)?;
    app.press(PLUS)?;
    app.press("role:button[Ảnh a01.jpg]")?;
    app.type_text("text:Nhắn tin", "Biển đây")?;
    app.press("role:button[Gửi]")?;
    let messages = waits(&mut app, &network, if leads { 2 } else { 1 })?;
    Ok((app, messages))
}

#[test]
fn only_whom_slow_mode_slows_keeps_the_words() -> Result<(), String> {
    let (_, messages) = in_a_slow_group(true)?;
    assert_eq!(messages[1]["p_body"], "Biển đây");
    let (mut app, messages) = in_a_slow_group(false)?;
    app.settle();
    assert_eq!(messages.len(), 1);
    app.wait_for("value:Biển đây").or_else(|_| app.wait_for("Biển đây"))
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

/// The first picture of the tray open to be changed.
fn changing(folder: &Folder) -> Result<(Headless, Arc<StubNetwork>), String> {
    std::fs::write(folder.0.join("gallery-real"), "").unwrap();
    let (mut app, network) = open(folder);
    open_lan(&mut app)?;
    app.press(PLUS)?;
    app.press("role:button[Ảnh a01.jpg]")?;
    // Twice, as an impatient finger does: that opens it once.
    app.press("role:button[Chỉnh sửa ảnh]")?;
    let _ = app.press("role:button[Chỉnh sửa ảnh]");
    app.wait_for("label:Ảnh đang sửa")?;
    Ok((app, network))
}

#[test]
fn a_picture_is_changed_before_it_is_sent() -> Result<(), String> {
    let folder = Folder::new();
    let (mut app, network) = changing(&folder)?;
    app.press("role:button[Xoay]")?;
    app.press("role:button[Gửi]")?;
    let messages = waits(&mut app, &network, 1)?;
    let file = &messages[0]["p_attachment"];
    assert_eq!((&file["kind"], file["width"].as_f64(), file["height"].as_f64()), (&"image".into(), Some(40.0), Some(80.0)));
    // Back in the chat, with nothing chosen any more, and without the copy.
    app.wait_for("text:Khỏe không?")?;
    app.wait_for_gone("role:button[Ảnh a01.jpg, đang chọn]", SOON)?;
    app.settle();
    assert_eq!(folder.files(), 1, "only the picture sent");
    assert_eq!(sent(&network, "send_message").len(), 1);
    Ok(())
}

#[test]
fn a_picture_that_was_not_changed_stays_chosen() -> Result<(), String> {
    let folder = Folder::new();
    let (mut app, network) = changing(&folder)?;
    app.press("role:button[Đóng]")?;
    app.wait_for("role:button[Ảnh a01.jpg, đang chọn]")?;
    app.settle();
    assert_eq!(folder.files(), 0, "the copy is gone");
    assert!(sent(&network, "send_message").is_empty());
    // Several at once are not changed, and neither is a video.
    app.press("role:button[Ảnh a02.jpg]")?;
    app.wait_for_gone("role:button[Chỉnh sửa ảnh]", SOON)?;
    app.press("role:button[Ảnh a02.jpg, đang chọn]")?;
    app.wait_for("role:button[Chỉnh sửa ảnh]")?;
    app.press("role:button[Ảnh a01.jpg, đang chọn]")?;
    app.press("role:button[Video bien.mp4, 0:12]")?;
    app.wait_for("role:button[Gửi 1]")?;
    assert_eq!(app.screen().count("role:button[Chỉnh sửa ảnh]")?, 0);
    Ok(())
}

#[test]
fn a_changed_picture_can_be_for_one_look() -> Result<(), String> {
    let folder = Folder::new();
    let (mut app, network) = changing(&folder)?;
    app.press("role:button[Đóng]")?;
    app.press("text:Xem một lần")?;
    app.press("role:button[Chỉnh sửa ảnh]")?;
    app.wait_for("label:Ảnh đang sửa")?;
    app.press("role:button[Lật]")?;
    app.press("role:button[Gửi]")?;
    let messages = waits(&mut app, &network, 1)?;
    assert_eq!(messages[0]["p_once"], true, "{}", messages[0]);
    Ok(())
}
