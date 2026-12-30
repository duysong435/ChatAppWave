use super::*;

#[test]
fn a_sticker_is_sent_with_one_press() -> Result<(), String> {
    let storage = signed_in();
    let mut app =
        launch(storage.clone(), &[LIST, FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/send_message", 503, "{}")]);
    open_lan(&mut app)?;
    app.press("role:button[Biểu cảm]")?;
    app.press("role:button[Sticker 🚀]")?;
    app.wait_for("Chờ kết nối, sẽ tự gửi lại.")?;
    let unsent: serde_json::Value = serde_json::from_str(&storage.entries()["chat:unsent"]).unwrap();
    assert_eq!((&unsent[0]["sticker"], &unsent[0]["body"]), (&"rocket".into(), &"🚀".into()));
    // It shows as its picture, not as the emoji.
    assert_eq!(app.screen().count("text:🚀")?, 0);
    Ok(())
}

#[test]
fn a_sticker_the_app_does_not_know_is_an_emoji() -> Result<(), String> {
    let rows = history(&[message("m1", 1, "u2", "🦖", "2026-12-28T10:00:00+00:00", r#","sticker":"dinosaur-egg""#)]);
    let mut app = start(true, &[LIST, FRIENDS, READ, ("GET /rest/v1/messages*", 200, &rows)]);
    app.wait_for("Lan")?;
    app.press("Lan")?;
    app.wait_for("text:🦖")
}

const S1: &str = "00000000-0000-4000-8000-000000000051";
const NONE_YET: (&str, u16, &str) = ("POST /rest/v1/rpc/my_stickers", 200, "[]");
const UPLOAD: (&str, u16, &str) = ("POST /storage/v1/object/chat-media/me/*", 200, "{}");
const PICTURE: (&str, u16, &str) = ("GET /storage/v1/object/authenticated/chat-media/*", 200, "picture");
const LATER: (&str, u16, &str) = ("POST /rest/v1/rpc/send_message", 503, "{}");

fn open_own(app: &mut Headless) -> Result<(), String> {
    open_lan(app)?;
    app.press("role:button[Biểu cảm]")?;
    app.press("role:button[Của tôi]")
}

fn made_of_a_photo(app: &mut Headless) -> Result<(), String> {
    app.press("role:button[Tạo sticker]")?;
    app.wait_for("Xem trước sticker")?;
    app.press("role:button[Trái tim]")?;
    app.press("role:button[Thêm vào sticker của tôi]")
}

#[test]
fn a_sticker_is_made_of_a_photo_and_sent() -> Result<(), String> {
    let (folder, storage) = (Folder::new(), signed_in());
    let mut app = launch_with(
        storage.clone(),
        &[LIST, FRIENDS, READ, HISTORY, NONE_YET, UPLOAD, ("POST /rest/v1/rpc/add_sticker", 204, ""), ("POST /storage/v1/object/copy", 200, "{}"), LATER],
        Some(&folder),
    );
    open_own(&mut app)?;
    app.wait_for("Chạm dấu cộng để tạo sticker từ ảnh của bạn.")?;
    made_of_a_photo(&mut app)?;
    // Back in the conversation, whose panel is still open.
    app.wait_for("role:button[Sticker của tôi]")?;
    assert_eq!(folder.files(), 1);
    app.press("role:button[Sticker của tôi]")?;
    app.wait_for("Chờ kết nối, sẽ tự gửi lại.")?;
    let unsent: serde_json::Value = serde_json::from_str(&storage.entries()["chat:unsent"]).unwrap();
    let file = &unsent[0]["attachment"];
    assert_eq!((&file["name"], &file["kind"], &unsent[0]["body"]), (&"wave-sticker.png".into(), &"image".into(), &"".into()));
    assert!(file["path"].as_str().unwrap().starts_with("c1/") && file["size"].as_f64().unwrap() > 100.0);
    assert!(unsent[0]["copy_of"].as_str().unwrap().starts_with("me/"));
    assert_eq!(folder.files(), 2);
    Ok(())
}

#[test]
fn one_sticker_too_many_is_refused() -> Result<(), String> {
    let folder = Folder::new();
    let routes = [LIST, FRIENDS, READ, HISTORY, NONE_YET, UPLOAD, ("POST /rest/v1/rpc/add_sticker", 400, r#"{"code":"CW019"}"#), ("DELETE /storage/v1/object/chat-media", 200, "[]")];
    let mut app = launch_with(signed_in(), &routes, Some(&folder));
    open_own(&mut app)?;
    made_of_a_photo(&mut app)?;
    app.wait_for("Bạn có tối đa 100 sticker. Xóa bớt rồi thêm lại.")?;
    // Its picture does not stay on the device.
    assert_eq!(folder.files(), 0);
    Ok(())
}

#[test]
fn a_sticker_of_the_user_is_removed() -> Result<(), String> {
    let (folder, one) = (Folder::new(), format!(r#"["{S1}"]"#));
    let routes = [LIST, FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/my_stickers", 200, &*one), PICTURE, ("POST /rest/v1/rpc/remove_sticker", 204, ""), ("DELETE /storage/v1/object/chat-media", 200, "[]")];
    let mut app = launch_with(signed_in(), &routes, Some(&folder));
    open_own(&mut app)?;
    app.wait_for("Nhấn giữ sticker để xóa.")?;
    choose(&mut app, "Xóa");
    app.long_press("role:button[Sticker của tôi]")?;
    app.wait_for_gone("role:button[Sticker của tôi]", SOON)?;
    app.wait_for("Chạm dấu cộng để tạo sticker từ ảnh của bạn.")
}

#[test]
fn own_stickers_that_do_not_load_are_asked_for_again() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/my_stickers", 503, "{}")]);
    open_own(&mut app)?;
    app.wait_for("Không tải được sticker của bạn.")?;
    app.wait_for("role:button[Thử lại]")
}

#[test]
fn the_sticker_of_somebody_else_can_be_kept() -> Result<(), String> {
    let folder = Folder::new();
    let file = format!(r#","attachment":{{"kind":"image","path":"c1/{S1}","name":"wave-sticker.png","size":10,"mime":"image/png","width":448,"height":448}}"#);
    let rows = history(&[message("m1", 1, "u2", "Khỏe không?", &in_seconds(-90), ""), message(S1, 2, "u2", "", &in_seconds(-60), &file)]);
    let routes = [LIST, FRIENDS, READ, ("GET /rest/v1/messages*", 200, &*rows), PICTURE, ("POST /storage/v1/object/copy", 200, "{}"), ("POST /rest/v1/rpc/add_sticker", 204, "")];
    let mut app = launch_with(signed_in(), &routes, Some(&folder));
    open_lan(&mut app)?;
    // Not a photo: pressing it opens nothing.
    app.wait_for("label:Sticker")?;
    app.long_press("label:Sticker")?;
    app.press("role:button[Thêm vào sticker của tôi]")?;
    app.wait_for("Đã thêm vào sticker của bạn.")
}

#[test]
fn the_panel_gives_way_to_the_keyboard() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, READ, HISTORY]);
    open_lan(&mut app)?;
    app.press("role:button[Biểu cảm]")?;
    app.wait_for("role:button[Sticker 🚀]")?;
    app.type_text("text:Nhắn tin", "Alo")?;
    app.wait_for_gone("role:button[Sticker 🚀]", SOON)?;
    app.press("role:button[Biểu cảm]")?;
    app.wait_for("role:button[Sticker 🚀]")?;
    app.back()?;
    app.wait_for_gone("role:button[Sticker 🚀]", SOON)?;
    app.wait_for("Khỏe không?")
}

#[test]
fn a_pack_from_the_store_is_at_hand_and_its_sticker_is_sent() -> Result<(), String> {
    let storage = signed_in();
    let mut app = launch(storage.clone(), &[LIST, FRIENDS, READ, HISTORY, LATER]);
    open_lan(&mut app)?;
    app.press("role:button[Biểu cảm]")?;
    app.wait_for("role:button[Cơ bản, đang chọn]")?;
    app.press("role:button[Kho sticker]")?;
    app.press("role:button[Thêm bộ Động vật]")?;
    app.wait_for("role:button[Bỏ bộ Động vật]")?;
    app.back()?;
    app.press("role:button[Động vật]")?;
    app.press("role:button[Sticker 🦊]")?;
    app.wait_for("Chờ kết nối, sẽ tự gửi lại.")?;
    let unsent: serde_json::Value = serde_json::from_str(&storage.entries()["chat:unsent"]).unwrap();
    assert_eq!((&unsent[0]["sticker"], &unsent[0]["body"]), (&"fox".into(), &"🦊".into()));
    app.wait_for("role:button[Gần đây]")?;
    drop(app);

    // Both are kept, and the one sent last comes first.
    let mut app = launch(storage, &[LIST, FRIENDS, READ, HISTORY, LATER]);
    open_lan(&mut app)?;
    app.press("role:button[Biểu cảm]")?;
    app.wait_for("role:button[Gần đây, đang chọn]")?;
    app.wait_for("role:button[Sticker 🦊]")?;
    app.wait_for("role:button[Động vật]")
}

#[test]
fn a_pack_that_is_taken_away_leaves_the_panel() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, READ, HISTORY]);
    open_lan(&mut app)?;
    app.press("role:button[Biểu cảm]")?;
    app.press("role:button[Kho sticker]")?;
    app.press("role:button[Bộ Ăn uống]")?;
    app.wait_for("label:Sticker 🍕")?;
    app.press("role:button[Thêm vào bảng sticker]")?;
    app.wait_for("role:button[Bỏ khỏi bảng sticker]")?;
    app.back()?;
    app.wait_for("role:button[Bỏ bộ Ăn uống]")?;
    app.back()?;
    app.press("role:button[Ăn uống]")?;
    app.wait_for("role:button[Sticker 🍕]")?;
    app.press("role:button[Kho sticker]")?;
    app.press("role:button[Bỏ bộ Ăn uống]")?;
    app.wait_for("role:button[Thêm bộ Ăn uống]")?;
    app.back()?;
    app.wait_for("role:button[Sticker 🚀]")?;
    app.wait_for_gone("role:button[Ăn uống]", SOON)
}

#[test]
fn the_sticker_of_a_message_leads_to_its_pack() -> Result<(), String> {
    let rows = history(&[
        message("m1", 1, "u2", "Khỏe không?", &in_seconds(-90), ""),
        message("m2", 2, "u2", "🦊", &in_seconds(-60), r#","sticker":"fox""#),
    ]);
    let mut app = start(true, &[LIST, FRIENDS, READ, ("GET /rest/v1/messages*", 200, &*rows)]);
    open_lan(&mut app)?;
    app.wait_for("label:Sticker")?;
    app.long_press("label:Sticker")?;
    app.press("role:button[Xem bộ sticker]")?;
    app.wait_for("text:Động vật")?;
    app.press("role:button[Thêm vào bảng sticker]")?;
    app.wait_for("role:button[Bỏ khỏi bảng sticker]")
}

#[test]
fn signing_out_forgets_the_packs() -> Result<(), String> {
    let storage = signed_in();
    let mut app = launch(storage.clone(), &[LIST, FRIENDS, ME, EMAIL, READ, HISTORY]);
    open_lan(&mut app)?;
    app.press("role:button[Biểu cảm]")?;
    app.press("role:button[Kho sticker]")?;
    app.press("role:button[Thêm bộ Động vật]")?;
    app.wait_for("role:button[Bỏ bộ Động vật]")?;
    assert!(storage.entries().contains_key("stickers"));
    app.back()?;
    app.back()?;
    app.back()?;
    open_tab(&mut app, ACCOUNT)?;
    choose(&mut app, "Đăng xuất");
    app.press("role:button[Đăng xuất]")?;
    app.wait_for("role:button[Đăng nhập]")?;
    assert!(!storage.entries().contains_key("stickers"));
    Ok(())
}
