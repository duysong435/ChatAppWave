//! Reporting, notifications that say little, and links to people.

use super::*;

const TAM: &str = r#"[{"id":"u4","username":"tam","display_name":"Tâm","avatar_path":null}]"#;

#[test]
fn a_message_is_reported_and_its_sender_blocked() -> Result<(), String> {
    let mut app = start(true, &[
        LIST, FRIENDS, READ, HISTORY,
        ("POST /rest/v1/rpc/report", 204, ""),
        ("POST /rest/v1/rpc/set_blocked", 204, ""),
    ]);
    open_lan(&mut app)?;
    app.long_press("Khỏe không?")?;
    let mut asked = 0;
    app.on_dialog(move |_| {
        asked += 1;
        DialogAnswer::Press(if asked == 1 { "Lừa đảo, giả mạo" } else { "Chặn" }.to_owned())
    });
    app.press("role:button[Báo cáo]")?;
    app.wait_for_gone("role:button[Báo cáo]", SOON)?;
    assert!(!app.shows("Máy chủ từ chối yêu cầu."));
    Ok(())
}

#[test]
fn too_many_reports_are_refused() -> Result<(), String> {
    let mut app =
        start(true, &[LIST, FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/report", 400, r#"{"code":"CW016"}"#)]);
    open_lan(&mut app)?;
    app.long_press("Khỏe không?")?;
    choose(&mut app, "Lý do khác");
    app.press("role:button[Báo cáo]")?;
    app.wait_for("Bạn đã gửi quá nhiều báo cáo hôm nay. Thử lại vào ngày mai.")
}

#[test]
fn notifications_hide_what_they_are_about_until_signed_out() -> Result<(), String> {
    let storage = signed_in();
    let mut app = launch(storage.clone(), &[LIST, FRIENDS, ("POST /auth/v1/logout*", 204, "")]);
    open_tab(&mut app, ACCOUNT)?;
    app.press("role:button[Khóa ứng dụng]")?;
    app.press("role:switch[Ẩn nội dung thông báo]")?;
    assert!(storage.entries().contains_key("push:hides"));
    app.back()?;
    choose(&mut app, "Đăng xuất");
    app.press("role:button[Đăng xuất]")?;
    app.wait_for("Đăng nhập")?;
    assert!(!storage.entries().contains_key("push:hides"));
    Ok(())
}

#[test]
fn a_link_leads_to_a_person() -> Result<(), String> {
    let mut app = start(true, &[
        LIST, FRIENDS,
        ("GET /rest/v1/profiles*eq.tam", 200, TAM),
        ("POST /rest/v1/rpc/add_friend", 204, ""),
    ]);
    app.wait_for("Lan")?;
    app.open_with_url("chatwave://user/tam")?;
    app.wait_for("text:Tâm")?;
    app.wait_for("text:@tam")?;
    app.press("role:button[Kết bạn]")
}

#[test]
fn a_link_to_nobody_says_so() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, ("GET /rest/v1/profiles*eq.tam", 200, "[]")]);
    app.wait_for("Lan")?;
    app.open_with_url("chatwave://user/tam")?;
    app.wait_for("Không tìm thấy người này. Có thể họ đã đổi tên người dùng.")
}

#[test]
fn the_own_code_shows() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, ME]);
    open_tab(&mut app, FRIENDS_TAB)?;
    app.press("role:button[Mã QR của tôi]")?;
    app.wait_for("label:Mã QR của bạn")?;
    app.wait_for("text:@toi")
}

#[test]
fn a_voice_message_plays_faster() -> Result<(), String> {
    let folder = Folder::new();
    let mut app = launch_with(signed_in(), &[
        LIST, FRIENDS, READ, ("GET /rest/v1/messages*", 200, WITH_FILES),
        ("GET /storage/v1/object/authenticated/chat-media/*", 200, "sound"),
    ], Some(&folder));
    open_lan(&mut app)?;
    app.wait_for("text:Tin thoại 1:05")?;
    assert!(!app.shows("label:Tốc độ phát"));
    app.press("text:Tin thoại 1:05")?;
    app.wait_for("text:1x")?;
    app.press("label:Tốc độ phát")?;
    app.wait_for("text:1,5x")?;
    app.press("label:Tốc độ phát")?;
    app.press("label:Tốc độ phát")?;
    app.wait_for("text:1x")
}
