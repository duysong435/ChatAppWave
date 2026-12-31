//! What files take on the device.

use super::{
    strangers::sent,
    *,
};

const PICTURE: &str = "0b9f3f0e-5a4e-4f0e-9a51-0d4b1d9d0001";
const VIDEO: &str = "0b9f3f0e-5a4e-4f0e-9a51-0d4b1d9d0002";

#[test]
fn pictures_are_removed_and_unsent_files_stay() -> Result<(), String> {
    let folder = Folder::new();
    let routes = [LIST, FRIENDS, READ, HISTORY, ("POST /storage/v1/object/chat-media/*", 400, "{}")];
    let routes = routes.map(|(route, status, body)| on_server(route, answer(status, body)));
    let network = Arc::new(StubNetwork::new(routes));
    let mut app = launch_against(Os::Android, signed_in(), network.clone(), Some(&folder));
    let media = folder.0.join("media");
    // A document that the server does not take: it is only here.
    open_lan(&mut app)?;
    app.press("role:button[Gửi ảnh, video hoặc file]")?;
    app.press("role:button[File]")?;
    app.wait_until("the document is kept", SOON, |_| folder.files() == 1)?;
    app.back()?;
    let mut picture = vec![0xff, 0xd8, 0xff];
    picture.resize(3 * 1024 * 1024, 0);
    std::fs::write(media.join(PICTURE), picture).unwrap();
    std::fs::write(media.join(VIDEO), b"\0\0\0\x20ftypisom\0\0\0\0").unwrap();
    std::fs::write(media.join(format!("{VIDEO}.jpg")), b"its picture").unwrap();

    open_tab(&mut app, ACCOUNT)?;
    app.press("text:Bộ nhớ")?;
    app.wait_for("text:Trống")?;
    app.wait_for("text:Dưới 0,1 MB")?;
    choose(&mut app, "Xóa");
    app.press("role:button[Xóa ảnh]")?;
    app.wait_until("the picture is gone", SOON, |_| !media.join(PICTURE).exists())?;
    assert!(media.join(VIDEO).exists());
    app.press("role:button[Xóa video và ghi âm]")?;
    app.wait_until("the video is gone, with its picture", SOON, |_| folder.files() == 1)?;
    app.press("role:button[1 GB]")?;
    app.wait_for("role:button[1 GB, đang chọn]")?;
    assert!(sent(&network, "send_message").is_empty());
    Ok(())
}
