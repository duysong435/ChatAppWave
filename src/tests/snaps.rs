//! Snaps: pictures taken on the spot and sent to friends.

use super::{
    strangers::{against, sent},
    *,
};

const ONE: &str = r#"{"id":"00000000-0000-4000-8000-000000000021","author_id":"u2","author_name":"Lan","author_picture":null,"body":"Biển đây","width":1080,"height":1080,"created_at":"2026-12-28T11:00:00+00:00","seen":false,"reaction":null,"people":0,"views":0,"reactions":[]}"#;
const OWN: &str = r#"{"id":"00000000-0000-4000-8000-000000000022","author_id":"me","author_name":"Tôi","author_picture":null,"body":"","width":1080,"height":1080,"created_at":"2026-12-28T10:00:00+00:00","seen":true,"reaction":null,"people":3,"views":2,"reactions":["🔥"]}"#;
const NO_POSTS: (&str, u16, &str) = ("POST /rest/v1/rpc/list_feed", 200, "[]");
const NO_MOMENTS: (&str, u16, &str) = ("POST /rest/v1/rpc/list_moments", 200, "[]");
const STORED: (&str, u16, &str) = ("POST /storage/v1/object/chat-media/*", 200, "{}");
const PICTURE: (&str, u16, &str) = ("GET /storage/v1/object/*", 200, "picture");
const TAKEN: (&str, u16, &str) = ("POST /rest/v1/rpc/send_message", 503, "{}");
const SHOOT: &str = "role:button[Chụp]";
const SEND: &str = "role:button[Gửi]";

fn with_folder(folder: &Folder, routes: &[(&str, u16, &str)]) -> (Headless, Arc<StubNetwork>) {
    let common = [LIST, FRIENDS, ME, READ, HISTORY, NO_POSTS, NO_MOMENTS, STORED, PICTURE];
    let routes = common.iter().chain(routes).map(|(route, status, body)| on_server(route, answer(*status, body)));
    let network = Arc::new(StubNetwork::new(routes));
    (launch_against(Os::Android, signed_in(), network.clone(), Some(folder)), network)
}

fn open_camera(app: &mut Headless) -> Result<(), String> {
    app.wait_for("Lan")?;
    open_tab(app, FEED)?;
    app.press("role:button[Chụp ảnh nhanh]")?;
    app.wait_for(SHOOT)
}

/// The camera is there a moment later.
fn shoot(app: &mut Headless) -> Result<(), String> {
    for _ in 0..40 {
        app.press(SHOOT)?;
        if app.wait_until("a picture", std::time::Duration::from_millis(100), |app| app.count(SEND).is_ok_and(|count| count == 1)).is_ok() {
            return Ok(());
        }
    }
    Err("no picture was taken".to_owned())
}

#[test]
fn a_picture_is_taken_and_sent_to_all_friends() -> Result<(), String> {
    let folder = Folder::new();
    let (mut app, network) = with_folder(&folder, &[
        ("POST /rest/v1/rpc/list_snaps", 200, "[]"),
        ("POST /rest/v1/rpc/create_snap", 204, ""),
    ]);
    open_camera(&mut app)?;
    shoot(&mut app)?;
    app.type_text("text:Thêm vài lời…", " Xin chào ")?;
    app.press(SEND)?;
    app.wait_until("it is sent", SOON, |_| !sent(&network, "create_snap").is_empty())?;
    let asked = &sent(&network, "create_snap")[0];
    assert_eq!((&asked["p_body"], &asked["p_width"], &asked["p_height"]), (&"Xin chào".into(), &4.into(), &4.into()));
    assert!(asked["p_to"].is_null(), "all friends");
    app.wait_for("role:button[Chụp ảnh nhanh]")?;
    assert_eq!(folder.files(), 1, "it shows from the device");
    Ok(())
}

#[test]
fn a_picture_goes_to_the_friends_chosen_and_a_refusal_is_explained() -> Result<(), String> {
    let folder = Folder::new();
    let (mut app, network) = with_folder(&folder, &[
        ("POST /rest/v1/rpc/list_snaps", 200, "[]"),
        ("POST /rest/v1/rpc/create_snap", 400, r#"{"code":"CW041","message":"too many snaps"}"#),
    ]);
    open_camera(&mut app)?;
    shoot(&mut app)?;
    app.press("role:button[Lan]")?;
    app.wait_for("role:button[Lan, đang chọn]")?;
    app.press(SEND)?;
    app.wait_for("Bạn gửi được tối đa 50 ảnh nhanh trong 24 giờ.")?;
    assert_eq!(sent(&network, "create_snap")[0]["p_to"], serde_json::json!(["u2"]));
    assert_eq!(folder.files(), 1, "to try again with");
    // Back returns to the camera, and leaves nothing.
    app.back()?;
    app.wait_for(SHOOT)?;
    assert_eq!(folder.files(), 0);
    Ok(())
}

#[test]
fn without_the_camera_a_picture_is_chosen() -> Result<(), String> {
    let folder = Folder::new();
    std::fs::write(folder.0.join("camera-answer"), "no").unwrap();
    let (mut app, _) = with_folder(&folder, &[("POST /rest/v1/rpc/list_snaps", 200, "[]")]);
    open_camera(&mut app)?;
    app.wait_for("text:Cần quyền camera. Bật trong Cài đặt của máy, hoặc chọn ảnh có sẵn.")?;
    app.press("role:button[Chọn ảnh có sẵn]")?;
    app.wait_for(SEND)?;
    app.press("role:button[Chụp lại]")?;
    app.wait_for(SHOOT)?;
    assert_eq!(folder.files(), 0);
    Ok(())
}

#[test]
fn a_new_picture_is_seen_and_gets_a_reaction_and_an_answer() -> Result<(), String> {
    let folder = Folder::new();
    let all = format!("[{ONE},{OWN}]");
    let (mut app, network) = with_folder(&folder, &[
        ("POST /rest/v1/rpc/list_snaps", 200, &all),
        ("POST /rest/v1/rpc/see_snap", 204, ""),
        ("POST /rest/v1/rpc/react_to_snap", 204, ""),
        TAKEN,
    ]);
    app.wait_for("Lan")?;
    open_tab(&mut app, FEED)?;
    app.wait_for("role:tab[Bảng tin, 1]")?;
    app.press("role:button[Ảnh nhanh: 1 ảnh mới]")?;
    app.wait_for("text:Biển đây")?;
    app.wait_until("Lan is told", SOON, |_| sent(&network, "see_snap").len() == 1)?;
    app.press("role:button[Thả 🔥]")?;
    app.wait_for("role:button[Thả 🔥, đang chọn]")?;
    app.press("role:button[Thả 🔥, đang chọn]")?;
    app.wait_until("it is taken back", SOON, |_| sent(&network, "react_to_snap").len() == 2)?;
    let given = sent(&network, "react_to_snap");
    assert_eq!((&given[0]["p_reaction"], &given[1]["p_reaction"]), (&"🔥".into(), &serde_json::Value::Null));
    app.type_text("text:Trả lời bằng tin nhắn…", "Đẹp quá")?;
    app.press("role:button[Gửi trả lời]")?;
    app.wait_for("text:Đã gửi vào cuộc trò chuyện.")?;
    app.wait_until("the picture goes first", SOON, |_| !sent(&network, "send_message").is_empty())?;
    let first = &sent(&network, "send_message")[0];
    assert_eq!((&first["p_attachment"]["kind"], &first["p_body"]), (&"image".into(), &"".into()));
    app.back()?;
    app.wait_for("role:tab[Bảng tin]")
}

#[test]
fn the_author_learns_who_saw_and_deletes() -> Result<(), String> {
    let all = format!("[{OWN}]");
    let who = r#"[{"user_id":"u2","display_name":"Lan","seen_at":"2026-12-28T11:30:00+00:00","reaction":"🔥"},{"user_id":"u4","display_name":"Tú","seen_at":null,"reaction":null}]"#;
    let (mut app, network) = against(&[
        LIST, FRIENDS, ME, NO_POSTS, NO_MOMENTS,
        ("POST /rest/v1/rpc/list_snaps", 200, &all),
        ("POST /rest/v1/rpc/snap_viewers", 200, who),
        ("POST /rest/v1/rpc/delete_snap", 204, ""),
    ]);
    app.wait_for("Lan")?;
    open_tab(&mut app, FEED)?;
    app.press("role:button[Ảnh nhanh: Chụp và gửi ngay cho bạn bè]")?;
    app.press("text:2/3 người đã xem 🔥")?;
    app.wait_for("text:Tú")?;
    app.wait_for("text:Chưa xem")?;
    app.back()?;
    choose(&mut app, "Xóa");
    app.press("role:button[Xóa ảnh này]")?;
    app.wait_until("it is deleted", SOON, |_| sent(&network, "delete_snap").len() == 1)?;
    app.wait_for_gone("role:button[Xóa ảnh này]", SOON)?;
    app.wait_for("text:Chụp ảnh nhanh")
}

#[test]
fn all_pictures_show_in_a_grid() -> Result<(), String> {
    let all = format!("[{ONE},{OWN}]");
    let mut app = start(true, &[
        LIST, FRIENDS, ME, NO_POSTS, NO_MOMENTS,
        ("POST /rest/v1/rpc/list_snaps", 200, &all),
        ("POST /rest/v1/rpc/see_snap", 204, ""),
    ]);
    app.wait_for("Lan")?;
    open_tab(&mut app, FEED)?;
    app.press("role:button[Ảnh nhanh: 1 ảnh mới]")?;
    app.wait_for("text:Biển đây")?;
    app.press("role:button[Xem tất cả]")?;
    app.press(&format!("role:button[Ảnh của bạn, {}]", crate::ui::moment("2026-12-28T10:00:00+00:00")))?;
    app.wait_for("text:2/3 người đã xem 🔥")
}

#[test]
fn the_widget_leads_to_the_pictures() -> Result<(), String> {
    // The user's own is the latest, but a friend's is on the widget.
    let newer = OWN.replace("T10:00", "T12:00");
    let all = format!("[{newer},{ONE}]");
    let (mut app, network) = against(&[
        LIST, FRIENDS, ("POST /rest/v1/rpc/list_snaps", 200, &all), ("POST /rest/v1/rpc/see_snap", 204, ""),
    ]);
    app.wait_for("Lan")?;
    app.open_with_url("chatwave://snaps/00000000-0000-4000-8000-000000000021")?;
    app.wait_for("text:Trả lời bằng tin nhắn…")?;
    app.wait_until("Lan is told", SOON, |_| sent(&network, "see_snap").len() == 1)?;
    app.back()?;
    app.open_with_url("chatwave://snaps")?;
    app.wait_for("text:2/3 người đã xem 🔥")
}

#[test]
fn a_drag_goes_to_the_next_picture() -> Result<(), String> {
    let all = format!("[{ONE},{OWN}]");
    let mut app = start(true, &[
        LIST, FRIENDS, ("POST /rest/v1/rpc/list_snaps", 200, &all), ("POST /rest/v1/rpc/see_snap", 204, ""),
    ]);
    app.wait_for("Lan")?;
    app.open_with_url("chatwave://snaps")?;
    app.wait_for("text:Trả lời bằng tin nhắn…")?;
    app.drag("text:Biển đây", point(px(0.0), px(-500.0)), DragOptions::default())?;
    app.wait_for("text:2/3 người đã xem 🔥")
}
