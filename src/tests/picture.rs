//! A picture as large as the screen, and changing it.

use super::{strangers::sent, *};

const ID: &str = "0192d3c4-0000-7000-8000-000000000001";
const KEPT: (&str, u16, &str) = ("POST /storage/v1/object/chat-media/*", 200, "{}");

/// The chat with Lan open, with a picture of `width` × `height` pixels in it that
/// is on the device already.
fn opened(sender: &str, (width, height): (u32, u32), more: &[(&str, u16, &str)]) -> Result<(Headless, Arc<StubNetwork>, Folder), String> {
    let folder = Folder::new();
    let media = folder.0.join("media");
    std::fs::create_dir_all(&media).unwrap();
    let pixels = vec![200; (width * height * 4) as usize];
    std::fs::write(media.join(ID), nsh_core::image::rgba_png(width, height, &pixels)).unwrap();
    let file = format!(
        r#","attachment":{{"kind":"image","path":"c1/{ID}","name":"a.png","size":90,"mime":"image/png","width":{width},"height":{height}}}"#
    );
    let rows = history(&[
        message(ID, 2, sender, "", &in_seconds(-11 * 60), &file),
        message("m1", 1, "u2", "Khỏe không?", &in_seconds(-3600), ""),
    ]);
    let mut routes = more.to_vec();
    routes.extend([LIST, FRIENDS, READ, ("GET /rest/v1/messages*", 200, rows.as_str())]);
    let routes = routes.into_iter().map(|(route, status, body)| on_server(route, answer(status, body)));
    let network = Arc::new(StubNetwork::new(routes));
    let mut app = launch_against(Os::Android, signed_in(), network.clone(), Some(&folder));
    open_lan(&mut app)?;
    app.press("label:Ảnh")?;
    app.wait_for("role:button[Quay lại]")?;
    Ok((app, network, folder))
}

/// The pictures saved on the device.
fn saved(folder: &Folder) -> Vec<image::RgbaImage> {
    let files = std::fs::read_dir(&folder.0).unwrap().flatten().map(|file| file.path());
    let pictures = files.filter(|path| path.file_name().unwrap().to_string_lossy().starts_with("Wave "));
    pictures.map(|path| image::open(path).unwrap().into_rgba8()).collect()
}

/// The picture of the message sent, as it is kept to be sent.
fn sent_picture(app: &mut Headless, network: &Arc<StubNetwork>, folder: &Folder) -> Result<image::RgbaImage, String> {
    app.wait_until("it is sent", SOON, |_| !sent(network, "send_message").is_empty())?;
    let message = &sent(network, "send_message")[0];
    let (id, file) = (message["p_id"].as_str().unwrap(), &message["p_attachment"]);
    let picture = image::load_from_memory(&std::fs::read(folder.0.join("media").join(id)).unwrap()).unwrap().into_rgba8();
    let told = (file["width"].as_f64().unwrap(), file["height"].as_f64().unwrap());
    assert_eq!(told, (f64::from(picture.width()), f64::from(picture.height())));
    Ok(picture)
}

#[test]
fn a_picture_says_who_sent_it_and_takes_a_reaction() -> Result<(), String> {
    let (mut app, network, _folder) = opened("u2", (1200, 900), &[("POST /rest/v1/rpc/react", 204, "")])?;
    app.wait_for("text:Lan")?;
    app.wait_for("text:11 phút trước")?;
    app.wait_for("text:HD")?;
    app.press("role:button[❤️]")?;
    app.wait_for("role:button[❤️, đang chọn]")?;
    assert_eq!(sent(&network, "react")[0]["p_emoji"], "❤️");
    app.press("role:button[❤️, đang chọn]")?;
    app.wait_for("role:button[❤️]")?;
    app.press("role:button[Chuyển tiếp]")?;
    app.wait_for("Chọn nơi gửi đến")?;
    app.back()?;
    app.wait_for("role:button[Chuyển tiếp]")
}

#[test]
fn a_tap_hides_the_bars() -> Result<(), String> {
    let (mut app, _network, _folder) = opened("u2", (40, 30), &[])?;
    assert!(!app.shows("HD"), "a small picture has no more to show");
    app.press("label:Ảnh toàn màn hình")?;
    app.wait_for_gone("role:button[Quay lại]", SOON)?;
    app.press("label:Ảnh toàn màn hình")?;
    app.press("role:button[Quay lại]")?;
    app.wait_for("text:Khỏe không?")
}

#[test]
fn a_refused_reaction_is_explained() -> Result<(), String> {
    let refused = ("POST /rest/v1/rpc/react", 400, r#"{"code":"CW005"}"#);
    let (mut app, _network, _folder) = opened("u2", (40, 30), &[refused])?;
    app.press("role:button[👍]")?;
    app.wait_for("Không tìm thấy, hoặc bạn không còn quyền.")?;
    assert_eq!(app.screen().count("role:button[👍, đang chọn]")?, 0);
    Ok(())
}

#[test]
fn a_picture_is_saved_on_the_device() -> Result<(), String> {
    let (mut app, _network, folder) = opened("u2", (40, 30), &[])?;
    app.press("role:button[Lưu ảnh về máy]")?;
    app.wait_for("Đã lưu vào thư viện ảnh.")?;
    assert_eq!(saved(&folder).iter().map(image::RgbaImage::dimensions).collect::<Vec<_>>(), [(40, 30)]);
    Ok(())
}

#[test]
fn an_own_picture_is_taken_back() -> Result<(), String> {
    let (mut app, network, _folder) = opened("me", (40, 30), &[("POST /rest/v1/rpc/recall_message", 204, "")])?;
    let mut answers = ["Thu hồi", "Thu hồi"].into_iter();
    app.on_dialog(move |_| DialogAnswer::Press(answers.next().unwrap().to_owned()));
    app.press("role:button[Thêm]")?;
    app.wait_for_gone("role:button[Quay lại]", SOON)?;
    app.wait_for("text:Khỏe không?")?;
    assert_eq!(sent(&network, "recall_message").len(), 1);
    Ok(())
}

#[test]
fn a_changed_picture_is_sent_as_a_new_one() -> Result<(), String> {
    let (mut app, network, folder) = opened("u2", (80, 40), &[KEPT])?;
    app.press("role:button[Chỉnh sửa]")?;
    app.wait_for("label:Ảnh đang sửa")?;
    assert_eq!(app.screen().count("role:button[Gửi]")?, 0, "nothing is changed yet");
    app.press("role:button[Xoay]")?;
    app.wait_for("role:button[Gửi]")?;
    app.settle();
    app.press("role:button[Vẽ]")?;
    app.press("role:button[Xanh dương]")?;
    app.press("role:button[Nét đậm]")?;
    app.drag("label:Vẽ lên ảnh", point(px(60.0), px(0.0)), DragOptions::default())?;
    app.press("role:button[Xong]")?;
    app.press("role:button[Gửi]")?;
    // Back where it is seen being sent.
    app.wait_for("text:Nhắn tin")?;
    let picture = sent_picture(&mut app, &network, &folder)?;
    assert_eq!(picture.dimensions(), (40, 80));
    let ([red, _, blue, _], corner) = (picture.get_pixel(22, 40).0, picture.get_pixel(1, 1).0);
    assert!(blue > 200 && red < 90, "the line: {red} {blue}");
    assert!(corner[0].abs_diff(200) < 12, "the rest: {corner:?}");
    Ok(())
}

#[test]
fn a_part_is_cut_out_and_taken_back() -> Result<(), String> {
    let (mut app, _network, folder) = opened("u2", (80, 40), &[])?;
    app.press("role:button[Chỉnh sửa]")?;
    app.wait_for("label:Ảnh đang sửa")?;
    app.press("role:button[Cắt]")?;
    app.wait_for("label:Khung cắt")?;
    // From the corner at the top left, far to the right.
    let frame = nsh_testing::TouchAction::Down { target: "label:Khung cắt".to_owned(), position: Some(point(px(2.0), px(2.0))) };
    let to = nsh_testing::TouchAction::Move { position: point(px(160.0), px(2.0)) };
    app.touch(&[nsh_testing::TouchPointer::new(1, vec![frame, to, nsh_testing::TouchAction::Up])])?;
    app.press("role:button[Cắt ảnh]")?;
    app.press("role:button[Lưu ảnh về máy]")?;
    app.wait_for("Đã lưu vào thư viện ảnh.")?;
    let (width, height) = saved(&folder)[0].dimensions();
    assert!((20..70).contains(&width) && height == 40, "{width} × {height}");
    app.press("role:button[Hoàn tác]")?;
    app.wait_for_gone("role:button[Hoàn tác]", SOON)?;
    // Nothing is lost by leaving now.
    app.press("role:button[Đóng]")?;
    app.wait_for("role:button[Quay lại]")
}

#[test]
fn leaving_changes_asks_first() -> Result<(), String> {
    let (mut app, _network, _folder) = opened("u2", (80, 40), &[])?;
    app.press("role:button[Chỉnh sửa]")?;
    app.wait_for("label:Ảnh đang sửa")?;
    app.press("role:button[Lật]")?;
    app.wait_for("role:button[Hoàn tác]")?;
    choose(&mut app, "Hủy");
    app.back()?;
    app.settle();
    assert_eq!(app.screen().count("label:Ảnh đang sửa")?, 1);
    choose(&mut app, "Bỏ");
    app.back()?;
    app.wait_for("role:button[Quay lại]")
}

#[test]
fn words_that_cannot_be_drawn_are_not_lost() -> Result<(), String> {
    // The engine of the tests draws nothing.
    let (mut app, _network, _folder) = opened("u2", (80, 40), &[])?;
    app.press("role:button[Chỉnh sửa]")?;
    app.wait_for("label:Ảnh đang sửa")?;
    app.press("role:button[Chữ]")?;
    app.type_text("text:Viết chữ, rồi kéo tới chỗ muốn đặt", "Đi biển")?;
    app.press("role:button[Xong]")?;
    app.wait_for("Máy này không viết được chữ lên ảnh.")?;
    app.wait_for("Đi biển")
}

#[test]
fn words_have_a_typeface_and_a_look() -> Result<(), String> {
    let (mut app, _network, _folder) = opened("u2", (80, 40), &[])?;
    app.press("role:button[Chỉnh sửa]")?;
    app.wait_for("label:Ảnh đang sửa")?;
    app.press("role:button[Chữ]")?;
    app.wait_for("role:button[Phông Be Vietnam Pro, đang chọn]")?;
    app.press("role:button[Phông Pacifico]")?;
    app.wait_for("role:button[Phông Pacifico, đang chọn]")?;
    app.wait_for("role:button[Phông Be Vietnam Pro]")?;
    for look in ["Bóng", "Viền", "Nền", "Trơn", "Bóng"] {
        app.wait_for(&format!("role:button[Kiểu chữ: {look}]"))?;
        app.press(&format!("role:button[Kiểu chữ: {look}]"))?;
    }
    // It stays for the next words.
    app.press("role:button[Hủy]")?;
    app.press("role:button[Chữ]")?;
    app.wait_for("role:button[Phông Pacifico, đang chọn]")
}
