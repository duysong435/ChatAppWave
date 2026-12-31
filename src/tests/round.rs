//! Round videos: recorded over the chat, played in it.

use super::{strangers::sent, *};

const PLUS: &str = "role:button[Gửi ảnh, video hoặc file]";
const RECORD: &str = "role:button[Bắt đầu quay]";
const SEND: &str = "role:button[Gửi video tròn]";
const TAKEN: (&str, u16, &str) = ("POST /rest/v1/rpc/send_message", 200, r#"{"id":"x","seq":2,"conversation_id":"c1","sender_id":"me","body":"","created_at":"2026-12-28T10:01:00+00:00"}"#);
const STORED: (&str, u16, &str) = ("POST /storage/v1/object/chat-media/*", 200, "{}");

fn open(folder: &Folder) -> Result<(Headless, Arc<StubNetwork>), String> {
    let routes = [LIST, FRIENDS, READ, HISTORY, STORED, TAKEN].map(|(route, status, body)| on_server(route, answer(status, body)));
    let network = Arc::new(StubNetwork::new(routes));
    let mut app = launch_against(Os::Android, signed_in(), network.clone(), Some(folder));
    open_lan(&mut app)?;
    app.press(PLUS)?;
    app.press("role:button[Video tròn]")?;
    Ok((app, network))
}

#[test]
fn a_round_video_is_recorded_and_sent() -> Result<(), String> {
    let folder = Folder::new();
    let (mut app, network) = open(&folder)?;
    app.wait_for("text:Chạm nút đỏ để quay, tối đa 1 phút")?;
    app.press(RECORD)?;
    app.wait_for("text:0:02 / 1:00")?;
    app.press(SEND)?;
    app.wait_until("it is sent", SOON, |_| !sent(&network, "send_message").is_empty())?;
    let file = sent(&network, "send_message")[0]["p_attachment"].clone();
    assert_eq!((&file["name"], &file["mime"], &file["kind"]), (&"wave-round.webm".into(), &"video/webm".into(), &"file".into()));
    assert_eq!((file["width"].as_f64(), file["size"].as_f64()), (Some(384.0), Some(11.0)), "both parts are there");
    assert!(file["duration"].as_f64().is_some_and(|seconds| seconds >= 2.0));
    // It shows in the chat, and the recorder is gone.
    app.wait_for("label:Video tròn")?;
    assert_eq!(app.screen().count(SEND)?, 0);
    Ok(())
}

#[test]
fn a_round_video_given_up_leaves_nothing() -> Result<(), String> {
    let folder = Folder::new();
    let (mut app, network) = open(&folder)?;
    app.wait_for("text:Chạm nút đỏ để quay, tối đa 1 phút")?;
    app.press(RECORD)?;
    app.wait_for("text:0:01 / 1:00")?;
    assert_eq!(folder.files(), 1);
    app.press("role:button[Hủy]")?;
    app.settle();
    assert_eq!((app.screen().count(SEND)?, folder.files()), (0, 0));
    assert!(sent(&network, "send_message").is_empty());
    Ok(())
}

#[test]
fn without_the_camera_the_chat_says_why() -> Result<(), String> {
    let folder = Folder::new();
    std::fs::write(folder.0.join("camera-answer"), "no").unwrap();
    let (mut app, _) = open(&folder)?;
    app.wait_for("text:Cần quyền camera và micro. Bật trong Cài đặt của máy.")?;
    assert_eq!((app.screen().count(RECORD)?, folder.files()), (0, 0));
    // Allowed after all: that is no longer said.
    std::fs::write(folder.0.join("camera-answer"), "yes").unwrap();
    app.press(PLUS)?;
    app.press("role:button[Video tròn]")?;
    app.wait_for(RECORD)?;
    assert!(!app.shows("Cần quyền camera và micro. Bật trong Cài đặt của máy."));
    Ok(())
}

/// Those of older versions, which some phones play for half a second.
#[test]
fn a_round_video_on_the_device_is_made_whole() -> Result<(), String> {
    use crate::media::webm::{mended, tests::recorded};
    const ID: &str = "00000000-0000-4000-8000-000000000001";
    let clip = r#","attachment":{"kind":"file","path":"c1/00000000-0000-4000-8000-000000000001","name":"wave-round.webm","size":1048576,"mime":"video/webm","width":384,"height":384,"duration":12}"#;
    let rows = history(&[message(ID, 1, "u2", "", &in_seconds(-90), clip)]);
    let folder = Folder::new();
    let file = folder.0.join("media").join(ID);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, recorded()).unwrap();
    let mut app = launch_with(signed_in(), &[LIST, FRIENDS, READ, ("GET /rest/v1/messages*", 200, &*rows)], Some(&folder));
    app.wait_for("Lan")?;
    app.press("Lan")?;
    app.wait_for("text:0:12")?;
    assert_eq!(std::fs::read(&file).ok(), mended(&recorded()));
    app.press("label:Video tròn")?;
    app.wait_for("text:0:00 / 0:12")
}

#[test]
fn a_round_video_plays_in_the_chat() -> Result<(), String> {
    let clip = r#","attachment":{"kind":"file","path":"c1/00000000-0000-4000-8000-000000000001","name":"wave-round.webm","size":1048576,"mime":"video/webm","width":384,"height":384,"duration":12}"#;
    let rows = history(&[message("00000000-0000-4000-8000-000000000001", 1, "u2", "", &in_seconds(-90), clip)]);
    let folder = Folder::new();
    let routes = [LIST, FRIENDS, READ, ("GET /rest/v1/messages*", 200, &*rows), ("GET /storage/v1/object/authenticated/*", 200, "video")];
    let mut app = launch_with(signed_in(), &routes, Some(&folder));
    app.wait_for("Lan")?;
    app.press("Lan")?;
    app.wait_for("text:0:12")?;
    app.press("label:Video tròn")?;
    // Where it is: no page opens for it.
    app.wait_for("text:0:00 / 0:12")?;
    app.wait_for("text:Nhắn tin")?;
    Ok(())
}
