//! Snaps: pictures taken on the spot and sent to friends.

use std::sync::Mutex;

use nsh_testing::{StubHandler, StubRoute};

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
    app.drag("text:Biển đây", point(px(-250.0), px(0.0)), DragOptions::default())?;
    app.wait_for("text:2/3 người đã xem 🔥")?;
    app.settle();
    // The last stays, and the one before comes back.
    app.drag("label:Ảnh của Bạn", point(px(-250.0), px(0.0)), DragOptions::default())?;
    app.settle();
    app.wait_for("text:2/3 người đã xem 🔥")?;
    app.drag("label:Ảnh của Bạn", point(px(250.0), px(0.0)), DragOptions::default())?;
    app.wait_for("text:Trả lời bằng tin nhắn…")?;
    app.settle();
    // A tap does what a drag does.
    app.press("text:Biển đây")?;
    app.wait_for("text:2/3 người đã xem 🔥")
}

/// A server whose snaps are `first`, until a test puts others in the list.
fn with_news(first: &str) -> (Headless, Arc<Mutex<String>>) {
    let list = Arc::new(Mutex::new(format!("[{first}]")));
    let told = list.clone();
    let common = [LIST, FRIENDS, ME, READ, HISTORY, NO_POSTS, NO_MOMENTS];
    let more = [("POST /rest/v1/rpc/see_snap", 204, ""), ("POST /rest/v1/rpc/react_to_snap", 204, "")];
    let mut routes: Vec<(String, StubRoute)> = common
        .iter()
        .chain(&more)
        .map(|(route, status, body)| on_server(route, answer(*status, body)))
        .map(|(route, response)| (route, StubRoute::Response(response)))
        .collect();
    let handler: StubHandler = Arc::new(move |_, reply| reply.send(answer(200, &told.lock().unwrap())));
    routes.push((format!("POST {SERVER}/rest/v1/rpc/list_snaps"), StubRoute::Handler(handler)));
    (launch_against(Os::Android, signed_in(), Arc::new(StubNetwork::new(routes)), None), list)
}

const NEWER: &str = r#"{"id":"00000000-0000-4000-8000-000000000024","author_id":"u3","author_name":"Minh","author_picture":null,"body":"Mới tinh","width":1080,"height":1080,"created_at":"2026-12-28T13:00:00+00:00","seen":false,"reaction":null,"people":0,"views":0,"reactions":[]}"#;

#[test]
fn what_is_being_written_outlasts_a_reaction_and_a_new_picture() -> Result<(), String> {
    let (mut app, list) = with_news(ONE);
    app.wait_for("Lan")?;
    app.open_with_url("chatwave://snaps")?;
    app.type_text("text:Trả lời bằng tin nhắn…", "Đang viết dở")?;
    app.press("role:button[Thả 🔥]")?;
    app.wait_for("role:button[Thả 🔥, đang chọn]")?;
    app.wait_for("text:Đang viết dở")?;
    // One that the device does not know has the list fetched again.
    *list.lock().unwrap() = format!("[{NEWER},{}]", ONE.replace(r#""reaction":null"#, r#""reaction":"🔥""#));
    app.open_with_url("chatwave://snaps/00000000-0000-4000-8000-000000000099")?;
    app.wait_for("text:Mới tinh")?;
    app.settle();
    // Still about Lan's.
    app.wait_for("text:Đang viết dở")?;
    app.wait_for("role:button[Thả 🔥, đang chọn]")
}

#[test]
fn the_widget_leads_to_a_picture_not_known_yet_from_any_page() -> Result<(), String> {
    let (mut app, list) = with_news(ONE);
    app.wait_for("Lan")?;
    app.open_with_url("chatwave://snaps")?;
    app.wait_for("text:Biển đây")?;
    app.press("role:button[Chụp ảnh nhanh]")?;
    app.wait_for(SHOOT)?;
    *list.lock().unwrap() = format!("[{NEWER},{ONE}]");
    app.open_with_url("chatwave://snaps/00000000-0000-4000-8000-000000000024")?;
    app.wait_for("text:Mới tinh")?;
    app.wait_until("the camera is closed", SOON, |app| app.count(SHOOT).is_ok_and(|count| count == 0))
}

#[test]
fn the_camera_is_tried_again_once_it_may_be_used() -> Result<(), String> {
    let folder = Folder::new();
    std::fs::write(folder.0.join("camera-answer"), "no").unwrap();
    std::fs::write(folder.0.join("asks-no-more"), "").unwrap();
    let (mut app, _) = with_folder(&folder, &[("POST /rest/v1/rpc/list_snaps", 200, "[]")]);
    app.answer_dialogs_myself();
    open_camera(&mut app)?;
    app.wait_for("text:Cần quyền camera. Bật trong Cài đặt của máy, hoặc chọn ảnh có sẵn.")?;
    app.wait_for("role:button[Mở cài đặt máy]")?;
    let asked = dialog(&mut app)?;
    assert!(asked.contains("Cho phép Wave dùng camera?") && asked.contains("“Máy ảnh”"), "{asked}");
    app.answer_dialog(DialogAnswer::Press("Mở cài đặt".to_owned()))?;
    std::fs::remove_file(folder.0.join("camera-answer")).unwrap();
    shoot(&mut app)
}

#[test]
fn a_picture_that_was_deleted_makes_way_for_the_next() -> Result<(), String> {
    let (mut app, list) = with_news(&format!("{NEWER},{ONE}"));
    app.wait_for("Lan")?;
    app.open_with_url("chatwave://snaps/00000000-0000-4000-8000-000000000021")?;
    app.press("role:button[Thả 🔥]")?;
    app.wait_for("role:button[Thả 🔥, đang chọn]")?;
    *list.lock().unwrap() = format!("[{NEWER}]");
    app.open_with_url("chatwave://snaps/00000000-0000-4000-8000-000000000099")?;
    app.wait_until("Lan's is gone", SOON, |app| app.count("text:Biển đây").is_ok_and(|count| count == 0))?;
    app.wait_for("text:Mới tinh")?;
    // Not what was given to the other one.
    app.wait_for("role:button[Thả 🔥]")
}

#[test]
fn a_picture_is_changed_before_friends_get_it() -> Result<(), String> {
    let folder = Folder::new();
    let (mut app, network) = with_folder(&folder, &[
        ("POST /rest/v1/rpc/list_snaps", 200, "[]"),
        ("POST /rest/v1/rpc/create_snap", 204, ""),
    ]);
    open_camera(&mut app)?;
    shoot(&mut app)?;
    let kept = |folder: &Folder| {
        let mut files = std::fs::read_dir(folder.0.join("media")).unwrap().flatten();
        (files.next().unwrap().file_name(), files.count())
    };
    let (before, _) = kept(&folder);
    app.type_text("text:Thêm vài lời…", "Xin chào")?;
    app.press("role:button[Chỉnh sửa]")?;
    app.wait_for("label:Ảnh đang sửa")?;
    app.press("role:button[Lật]")?;
    app.press("role:button[Xong]")?;
    app.wait_for(SEND)?;
    app.settle();
    let (after, others) = kept(&folder);
    assert!(before != after && others == 0, "the changed one takes the place of the other");
    app.press(SEND)?;
    app.wait_until("it is sent", SOON, |_| !sent(&network, "create_snap").is_empty())?;
    let asked = &sent(&network, "create_snap")[0];
    assert_eq!((&asked["p_body"], &asked["p_width"], &asked["p_height"]), (&"Xin chào".into(), &4.into(), &4.into()));
    Ok(())
}

/// The pile beside the conversations; its name says how many are new.
fn pile(app: &mut Headless) -> Result<String, String> {
    let names = ["", ", 1 ảnh mới", ", 2 ảnh mới", ", 3 ảnh mới"].map(|new| format!("role:button[Xem ảnh nhanh{new}]"));
    let there = |screen: &nsh_testing::Screen| names.iter().find(|name| screen.count(name).is_ok_and(|count| count == 1)).cloned();
    app.wait_until("the pile is there", SOON, |app| there(app).is_some())?;
    Ok(there(app.screen()).unwrap())
}

#[test]
fn friends_pictures_look_out_beside_the_conversations() -> Result<(), String> {
    let (mut app, list) = with_news(&format!("{NEWER},{ONE}"));
    let there = pile(&mut app)?;
    // Not over what is searched for.
    app.type_text("text:Tìm kiếm", "Lan")?;
    app.wait_for_gone(&there, SOON)?;
    app.back()?;
    let there = pile(&mut app)?;
    app.press(&there)?;
    app.wait_for("text:Mới tinh")?;
    app.back()?;
    let there = pile(&mut app)?;
    app.drag(&there, point(px(80.0), px(0.0)), DragOptions::default())?;
    app.wait_for_gone(&there, SOON)?;
    // A new one brings it back.
    let newest = NEWER.replace("000000000024", "000000000025").replace("T13:00", "T14:00").replace("Mới tinh", "Vừa xong");
    *list.lock().unwrap() = format!("[{newest},{NEWER},{ONE}]");
    app.open_with_url("chatwave://snaps/00000000-0000-4000-8000-000000000025")?;
    app.wait_for("text:Vừa xong")?;
    app.back()?;
    pile(&mut app).map(drop)
}

#[test]
fn own_pictures_do_not_look_out_beside_the_conversations() -> Result<(), String> {
    let (mut app, _) = with_news(OWN);
    app.wait_for("Lan")?;
    app.open_with_url("chatwave://snaps")?;
    app.wait_for("text:2/3 người đã xem 🔥")?;
    app.back()?;
    app.settle();
    assert_eq!(app.screen().count("role:button[Xem ảnh nhanh]")?, 0);
    Ok(())
}

#[test]
fn a_picture_that_cannot_be_fetched_is_not_asked_for_without_end() -> Result<(), String> {
    let folder = Folder::new();
    let all = format!("[{ONE}]");
    let list = ("POST /rest/v1/rpc/list_snaps", 200, all.as_str());
    let routes = [LIST, FRIENDS, list, ("GET /storage/v1/object/*", 404, "{}")];
    let routes = routes.map(|(route, status, body)| on_server(route, answer(status, body)));
    let network = Arc::new(StubNetwork::new(routes));
    let mut app = launch_against(Os::Android, signed_in(), network.clone(), Some(&folder));
    pile(&mut app)?;
    for _ in 0..20 {
        app.settle();
    }
    let asked = network.requests().iter().filter(|request| request.url.contains("/chat-media/")).count();
    assert!((1..=3).contains(&asked), "{asked} times");
    Ok(())
}
