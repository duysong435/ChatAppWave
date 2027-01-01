//! Snaps: pictures taken on the spot and sent to friends.

use std::sync::Mutex;

use nsh_core::prelude::*;
use nsh_testing::{DialogAnswer, StubHandler, StubRoute};

use super::{
    strangers::{against, sent},
    *,
};
use crate::push::{self, Pressed};

const ONE: &str = r#"{"id":"00000000-0000-4000-8000-000000000021","author_id":"u2","author_name":"Lan","author_picture":null,"body":"Biển đây","width":1080,"height":1080,"created_at":"2026-12-28T11:00:00+00:00","seen":false,"reaction":null,"people":0,"views":0,"reactions":[]}"#;
const OWN: &str = r#"{"id":"00000000-0000-4000-8000-000000000022","author_id":"me","author_name":"Tôi","author_picture":null,"body":"","width":1080,"height":1080,"created_at":"2026-12-28T10:00:00+00:00","seen":true,"reaction":null,"people":3,"views":2,"reactions":["🔥"]}"#;
const NO_POSTS: (&str, u16, &str) = ("POST /rest/v1/rpc/list_feed", 200, "[]");
const NO_MOMENTS: (&str, u16, &str) = ("POST /rest/v1/rpc/list_moments", 200, "[]");
const STORED: (&str, u16, &str) = ("POST /storage/v1/object/chat-media/*", 200, "{}");
const PICTURE: (&str, u16, &str) = ("GET /storage/v1/object/*", 200, "picture");
const TAKEN: (&str, u16, &str) = ("POST /rest/v1/rpc/send_message", 503, "{}");
const SHOOT: &str = "role:button[Chụp]";
const SEND: &str = "role:button[Gửi cho mọi bạn bè]";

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
    until(&mut app, "it is sent", || !sent(&network, "create_snap").is_empty())?;
    let asked = &sent(&network, "create_snap")[0];
    assert_eq!((&asked["p_body"], &asked["p_width"], &asked["p_height"]), (&"Xin chào".into(), &4.into(), &4.into()));
    assert!(asked["p_to"].is_null(), "all friends");
    app.wait_for("role:button[Chụp ảnh nhanh]")?;
    app.wait_for_gone("role:button[Hoàn tác]", SOON)?;
    assert_eq!(folder.files(), 1, "it shows from the device");
    Ok(())
}

#[test]
fn a_picture_is_taken_back_before_anybody_can_see_it() -> Result<(), String> {
    let folder = Folder::new();
    let (mut app, network) = with_folder(&folder, &[
        ("POST /rest/v1/rpc/list_snaps", 200, "[]"),
        ("POST /rest/v1/rpc/create_snap", 204, ""),
        ("DELETE /storage/v1/object/chat-media", 200, "[]"),
    ]);
    open_camera(&mut app)?;
    shoot(&mut app)?;
    app.type_text("text:Thêm vài lời…", "Nhầm rồi")?;
    app.press(SEND)?;
    // The page does not wait for the server.
    app.wait_for("text:Gửi cho mọi bạn bè")?;
    app.press("role:button[Hoàn tác]")?;
    // As it was, to be changed or dropped.
    app.wait_for("text:Nhầm rồi")?;
    app.wait_for(SEND)?;
    let deleted = |network: &StubNetwork| network.requests().iter().filter(|asked| asked.method == "DELETE").count();
    until(&mut app, "what was uploaded is deleted", || deleted(&network) == 1)?;
    assert!(sent(&network, "create_snap").is_empty(), "the server was told of it");
    app.back()?;
    app.wait_for(SHOOT)?;
    assert_eq!(folder.files(), 0);
    Ok(())
}

#[test]
fn a_picture_that_was_under_way_goes_when_the_app_starts_again() -> Result<(), String> {
    let folder = Folder::new();
    let id = "00000000-0000-4000-8000-000000000031";
    std::fs::create_dir_all(folder.0.join("media")).unwrap();
    std::fs::write(folder.0.join("media").join(id), "picture").unwrap();
    let kept = format!(r#"[{{"picture":{{"id":"{id}","width":4,"height":4}},"body":"Xin chào","to":["u2"]}}]"#);
    let storage = MemoryStorage::new([
        ("session".to_owned(), SESSION.to_owned()),
        ("snaps:leaving".to_owned(), kept),
    ]);
    let routes = [LIST, FRIENDS, ME, READ, HISTORY, NO_POSTS, NO_MOMENTS, STORED,
        ("POST /rest/v1/rpc/list_snaps", 200, "[]"), ("POST /rest/v1/rpc/create_snap", 204, "")];
    let routes = routes.iter().map(|(route, status, body)| on_server(route, answer(*status, body)));
    let network = Arc::new(StubNetwork::new(routes));
    let mut app = launch_against(Os::Android, storage.clone(), network.clone(), Some(&folder));
    until(&mut app, "it is sent", || sent(&network, "create_snap").len() == 1)?;
    let asked = &sent(&network, "create_snap")[0];
    assert_eq!((&asked["p_id"], &asked["p_to"]), (&id.into(), &serde_json::json!(["u2"])));
    until(&mut app, "it is not kept any more", || !storage.entries().contains_key("snaps:leaving"))
}

#[test]
fn who_gets_it_is_remembered_and_said() -> Result<(), String> {
    let folder = Folder::new();
    let (mut app, network) = with_folder(&folder, &[
        ("POST /rest/v1/rpc/list_snaps", 200, "[]"),
        ("POST /rest/v1/rpc/create_snap", 204, ""),
    ]);
    // The camera beside the conversations is one press away.
    app.press("role:button[Chụp cho bạn bè]")?;
    app.wait_for(SHOOT)?;
    shoot(&mut app)?;
    app.press("role:button[Lan]")?;
    app.press("role:button[Gửi cho Lan]")?;
    until(&mut app, "it is sent", || sent(&network, "create_snap").len() == 1)?;
    app.press("role:button[Chụp cho bạn bè]")?;
    app.wait_for(SHOOT)?;
    app.press(SHOOT)?;
    app.wait_for("role:button[Gửi cho Lan]")
}

#[test]
fn a_picture_is_answered_with_one_for_its_author_only() -> Result<(), String> {
    let folder = Folder::new();
    let all = format!("[{ONE}]");
    let (mut app, network) = with_folder(&folder, &[
        ("POST /rest/v1/rpc/list_snaps", 200, &all),
        ("POST /rest/v1/rpc/see_snap", 204, ""),
        ("POST /rest/v1/rpc/create_snap", 204, ""),
    ]);
    app.wait_for("Lan")?;
    app.open_with_url("chatwave://snaps")?;
    app.press("role:button[Chụp đáp lại]")?;
    app.wait_for(SHOOT)?;
    app.press(SHOOT)?;
    app.press("role:button[Gửi cho Lan]")?;
    // Back at Lan's.
    app.wait_for("text:Biển đây")?;
    until(&mut app, "it is sent", || sent(&network, "create_snap").len() == 1)?;
    assert_eq!(sent(&network, "create_snap")[0]["p_to"], serde_json::json!(["u2"]));
    // The next one is for all again.
    app.press("role:button[Chụp ảnh nhanh]")?;
    app.wait_for(SHOOT)?;
    app.press(SHOOT)?;
    app.wait_for(SEND)
}

#[test]
fn a_choice_of_friends_that_are_none_any_more_does_not_become_all() -> Result<(), String> {
    let folder = Folder::new();
    let storage = MemoryStorage::new([
        ("session".to_owned(), SESSION.to_owned()),
        ("snaps:audience".to_owned(), r#"["u9"]"#.to_owned()),
    ]);
    let routes = [LIST, FRIENDS, ME, READ, HISTORY, NO_POSTS, NO_MOMENTS, STORED,
        ("POST /rest/v1/rpc/list_snaps", 200, "[]"), ("POST /rest/v1/rpc/create_snap", 204, "")];
    let routes = routes.iter().map(|(route, status, body)| on_server(route, answer(*status, body)));
    let mut app = launch_against(Os::Android, storage, Arc::new(StubNetwork::new(routes)), Some(&folder));
    app.press("role:button[Chụp cho bạn bè]")?;
    app.wait_for(SHOOT)?;
    app.press(SHOOT)?;
    app.wait_for("role:button[Chọn người nhận]")?;
    app.settle();
    assert_eq!(app.screen().count(SEND)?, 0);
    app.press("role:button[Mọi bạn bè]")?;
    app.wait_for(SEND)
}

#[test]
fn an_answer_stays_for_its_author_whom_the_list_of_friends_lacks() -> Result<(), String> {
    let folder = Folder::new();
    let all = format!("[{}]", ONE.replace(r#""u2""#, r#""u9""#).replace("Lan", "Hoa"));
    let (mut app, network) = with_folder(&folder, &[
        ("POST /rest/v1/rpc/list_snaps", 200, &all),
        ("POST /rest/v1/rpc/see_snap", 204, ""),
        ("POST /rest/v1/rpc/create_snap", 204, ""),
    ]);
    app.wait_for("Lan")?;
    app.open_with_url("chatwave://snaps")?;
    app.press("role:button[Chụp đáp lại]")?;
    app.wait_for(SHOOT)?;
    app.press(SHOOT)?;
    app.press("role:button[Gửi cho Hoa]")?;
    until(&mut app, "it is sent", || sent(&network, "create_snap").len() == 1)?;
    assert_eq!(sent(&network, "create_snap")[0]["p_to"], serde_json::json!(["u9"]));
    Ok(())
}

#[test]
fn a_picture_goes_by_itself_once_the_server_answers_again() -> Result<(), String> {
    let folder = Folder::new();
    let up = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let common = [LIST, FRIENDS, ME, READ, HISTORY, NO_POSTS, NO_MOMENTS, STORED, ("POST /rest/v1/rpc/list_snaps", 200, "[]")];
    let mut routes: Vec<(String, StubRoute)> = common
        .iter()
        .map(|(route, status, body)| on_server(route, answer(*status, body)))
        .map(|(route, response)| (route, StubRoute::Response(response)))
        .collect();
    let is_up = up.clone();
    let handler: StubHandler = Arc::new(move |_, reply| {
        let status = if is_up.load(std::sync::atomic::Ordering::Relaxed) { 204 } else { 503 };
        reply.send(answer(status, ""));
    });
    routes.push((format!("POST {SERVER}/rest/v1/rpc/create_snap"), StubRoute::Handler(handler)));
    let network = Arc::new(StubNetwork::new(routes));
    let mut app = launch_against(Os::Android, signed_in(), network.clone(), Some(&folder));
    open_camera(&mut app)?;
    shoot(&mut app)?;
    app.press(SEND)?;
    app.wait_for("text:Chưa gửi được. Ảnh tự gửi lại khi có mạng.")?;
    up.store(true, std::sync::atomic::Ordering::Relaxed);
    app.wait_for_gone("text:Chưa gửi được. Ảnh tự gửi lại khi có mạng.", SOON)?;
    let asked = sent(&network, "create_snap");
    assert!(asked.len() > 1 && asked.iter().all(|one| one["p_id"] == asked[0]["p_id"]), "it is the same one each time");
    assert_eq!(folder.files(), 1);
    Ok(())
}

#[test]
fn one_given_up_is_deleted_as_the_server_may_have_it() -> Result<(), String> {
    let folder = Folder::new();
    let (mut app, network) = with_folder(&folder, &[
        ("POST /rest/v1/rpc/list_snaps", 200, "[]"),
        ("POST /rest/v1/rpc/create_snap", 503, ""),
        ("POST /rest/v1/rpc/delete_snap", 204, ""),
        ("DELETE /storage/v1/object/chat-media", 200, "[]"),
    ]);
    open_camera(&mut app)?;
    shoot(&mut app)?;
    app.press(SEND)?;
    app.wait_for("role:button[Bỏ ảnh này]")?;
    app.press("role:button[Bỏ ảnh này]")?;
    until(&mut app, "it is deleted", || sent(&network, "delete_snap").len() == 1)?;
    assert_eq!(sent(&network, "delete_snap")[0]["p_id"], sent(&network, "create_snap")[0]["p_id"]);
    assert_eq!(folder.files(), 0);
    Ok(())
}

#[test]
fn a_new_picture_stays_when_the_one_before_is_taken_back() -> Result<(), String> {
    let folder = Folder::new();
    let (mut app, network) = with_folder(&folder, &[
        ("POST /rest/v1/rpc/list_snaps", 200, "[]"),
        ("POST /rest/v1/rpc/create_snap", 204, ""),
        ("DELETE /storage/v1/object/chat-media", 200, "[]"),
    ]);
    open_camera(&mut app)?;
    shoot(&mut app)?;
    app.type_text("text:Thêm vài lời…", "Ảnh trước")?;
    app.press(SEND)?;
    app.press("role:button[Chụp ảnh nhanh]")?;
    app.wait_for(SHOOT)?;
    app.press(SHOOT)?;
    app.wait_for(SEND)?;
    app.press("role:button[Hoàn tác]")?;
    app.wait_for_gone("role:button[Hoàn tác]", SOON)?;
    app.wait_for(SEND)?;
    app.settle();
    assert_eq!(app.screen().count("text:Ảnh trước")?, 0);
    assert_eq!(folder.files(), 1, "only that of the new one");
    assert!(sent(&network, "create_snap").is_empty());
    Ok(())
}

#[test]
fn who_gets_it_after_it_was_taken_back_is_remembered() -> Result<(), String> {
    let folder = Folder::new();
    let (mut app, network) = with_folder(&folder, &[
        ("POST /rest/v1/rpc/list_snaps", 200, "[]"),
        ("POST /rest/v1/rpc/create_snap", 204, ""),
        ("DELETE /storage/v1/object/chat-media", 200, "[]"),
    ]);
    open_camera(&mut app)?;
    shoot(&mut app)?;
    app.press(SEND)?;
    app.press("role:button[Hoàn tác]")?;
    app.wait_for(SEND)?;
    app.press("role:button[Lan]")?;
    app.press("role:button[Gửi cho Lan]")?;
    until(&mut app, "it is sent", || sent(&network, "create_snap").len() == 1)?;
    assert_eq!(sent(&network, "create_snap")[0]["p_to"], serde_json::json!(["u2"]));
    app.press("role:button[Chụp ảnh nhanh]")?;
    app.wait_for(SHOOT)?;
    app.press(SHOOT)?;
    app.wait_for("role:button[Gửi cho Lan]")
}

#[test]
fn friends_pictures_come_before_the_users_own() -> Result<(), String> {
    let (mut app, _) = with_news(&format!("{},{ONE}", OWN.replace("T10:00", "T15:00")));
    app.wait_for("Lan")?;
    app.open_with_url("chatwave://snaps")?;
    app.wait_for("text:Biển đây")?;
    app.drag("text:Biển đây", point(px(-250.0), px(0.0)), DragOptions::default())?;
    app.wait_for("text:2/3 người đã xem 🔥")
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
    app.press("role:button[Gửi cho Lan]")?;
    app.wait_for("Bạn gửi được tối đa 50 ảnh nhanh trong 24 giờ.")?;
    assert_eq!(sent(&network, "create_snap")[0]["p_to"], serde_json::json!(["u2"]));
    assert_eq!(folder.files(), 1, "to try again with");
    app.press("role:button[Thử lại]")?;
    until(&mut app, "it is tried again", || sent(&network, "create_snap").len() == 2)?;
    app.press("role:button[Bỏ ảnh này]")?;
    app.wait_for_gone("role:button[Bỏ ảnh này]", SOON)?;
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
    until(&mut app, "Lan is told", || sent(&network, "see_snap").len() == 1)?;
    app.press("role:button[Thả 🔥]")?;
    app.wait_for("role:button[Thả 🔥, đang chọn]")?;
    app.press("role:button[Thả 🔥, đang chọn]")?;
    until(&mut app, "it is taken back", || sent(&network, "react_to_snap").len() == 2)?;
    let given = sent(&network, "react_to_snap");
    assert_eq!((&given[0]["p_reaction"], &given[1]["p_reaction"]), (&"🔥".into(), &serde_json::Value::Null));
    app.type_text("text:Trả lời bằng tin nhắn…", "Đẹp quá")?;
    app.press("role:button[Gửi trả lời]")?;
    app.wait_for("text:Đã gửi vào cuộc trò chuyện.")?;
    until(&mut app, "it is sent", || !sent(&network, "send_message").is_empty())?;
    // The picture goes first, and the words answer it.
    let answer = &sent(&network, "send_message")[0];
    assert_eq!((&answer["p_attachment"]["kind"], &answer["p_attachment"]["width"]), (&"image".into(), &1080.0.into()));
    app.back()?;
    app.wait_for("role:tab[Bảng tin]")
}

#[test]
fn an_answer_says_which_picture_it_is_about_when_that_is_not_here() -> Result<(), String> {
    let folder = Folder::new();
    let list = format!("[{ONE}]");
    // The first route that fits answers.
    let common = [LIST, FRIENDS, ME, READ, HISTORY, NO_POSTS, NO_MOMENTS, TAKEN];
    let more = [
        ("GET /storage/v1/object/*", 404, "{}"),
        ("POST /rest/v1/rpc/list_snaps", 200, list.as_str()),
        ("POST /rest/v1/rpc/see_snap", 204, ""),
    ];
    let routes = common.iter().chain(&more).map(|(route, status, body)| on_server(route, answer(*status, body)));
    let network = Arc::new(StubNetwork::new(routes));
    let mut app = launch_against(Os::Android, signed_in(), network.clone(), Some(&folder));
    app.wait_for("Lan")?;
    app.open_with_url("chatwave://snaps")?;
    app.type_text("text:Trả lời bằng tin nhắn…", "Đẹp quá")?;
    app.press("role:button[Gửi trả lời]")?;
    until(&mut app, "it is sent", || !sent(&network, "send_message").is_empty())?;
    let answer = &sent(&network, "send_message")[0];
    let words = answer["p_body"].as_str().unwrap();
    assert!(words.starts_with("Trả lời ảnh nhanh") && words.ends_with("“Biển đây”:\nĐẹp quá"), "{words}");
    assert!(answer["p_attachment"].is_null());
    Ok(())
}

#[test]
fn any_emoji_can_be_given_and_shows_as_the_one_chosen() -> Result<(), String> {
    let folder = Folder::new();
    let all = format!("[{ONE}]");
    let (mut app, network) = with_folder(&folder, &[
        ("POST /rest/v1/rpc/list_snaps", 200, &all),
        ("POST /rest/v1/rpc/see_snap", 204, ""),
        ("POST /rest/v1/rpc/react_to_snap", 204, ""),
    ]);
    let closed = |app: &mut Headless| {
        app.wait_until("the choice is closed", SOON, |app| app.count("role:button[Thả 🎉]").is_ok_and(|count| count == 0))
    };
    app.wait_for("Lan")?;
    app.open_with_url("chatwave://snaps")?;
    // Back closes the choice, not the page.
    app.press("role:button[Icon khác]")?;
    app.wait_for("role:button[Thả 🎉]")?;
    app.back()?;
    closed(&mut app)?;
    app.press("role:button[Icon khác]")?;
    app.press("role:button[Thả 🎉]")?;
    app.wait_for("role:button[Icon khác, đang chọn 🎉]")?;
    closed(&mut app)?;
    // The same one again takes it back.
    app.press("role:button[Icon khác, đang chọn 🎉]")?;
    app.press("role:button[Thả 🎉, đang chọn]")?;
    app.wait_for("role:button[Icon khác]")?;
    until(&mut app, "both are told", || sent(&network, "react_to_snap").len() == 2)?;
    let given = sent(&network, "react_to_snap");
    assert_eq!((&given[0]["p_reaction"], &given[1]["p_reaction"]), (&"🎉".into(), &serde_json::Value::Null));
    Ok(())
}

/// The app, and what presses the notification of a reaction: only Android has them.
#[component]
fn WithReaction() -> impl IntoElement {
    let pressed = || {
        spawn(push::open(Pressed::Snap("00000000-0000-4000-8000-000000000022".to_owned())));
    };
    let button = crate::ui::pill_button("Thông báo", true, pressed);
    view().flex_1().child(crate::app()).child(view().absolute().top(px(300.0)).left_0().child(button))
}

#[test]
fn a_pressed_reaction_opens_the_picture_it_is_for() -> Result<(), String> {
    // That of a friend is on top of it.
    let all = format!("[{ONE},{OWN}]");
    let routes = [
        LIST, FRIENDS, READ, HISTORY,
        ("POST /rest/v1/rpc/list_snaps", 200, &all), ("POST /rest/v1/rpc/see_snap", 204, ""),
    ];
    let network = Arc::new(StubNetwork::new(routes.map(|(route, status, body)| on_server(route, answer(status, body)))));
    let mut config = EngineConfig {
        network: Some(network.clone()),
        storage: Some(signed_in()),
        ..EngineConfig::new(Root::of::<WithReaction>())
    };
    config.environment.os = Os::Android;
    let mut app = Headless::start(config).unwrap();
    app.wait_for("Lan")?;
    app.press("Lan")?;
    app.wait_for("Khỏe không?")?;
    app.press("role:button[Thông báo]")?;
    app.wait_for("text:2/3 người đã xem 🔥")?;
    assert!(sent(&network, "see_snap").is_empty(), "the friend's was not looked at");
    Ok(())
}

#[test]
fn a_picture_that_nobody_saw_in_time_is_gone() -> Result<(), String> {
    let sent = chrono::Utc::now() - chrono::TimeDelta::hours(24) + chrono::TimeDelta::seconds(3);
    let (mut app, list) = with_news(&ONE.replace("2026-12-28T11:00:00+00:00", &sent.to_rfc3339()));
    app.wait_for("role:button[Xem ảnh nhanh, 1 ảnh mới]")?;
    // The server has it no more, and says nothing of that.
    "[]".clone_into(&mut list.lock().unwrap());
    app.wait_for_gone("role:button[Xem ảnh nhanh, 1 ảnh mới]", std::time::Duration::from_secs(10))?;
    app.wait_for("role:button[Chụp cho bạn bè]")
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
    until(&mut app, "it is deleted", || sent(&network, "delete_snap").len() == 1)?;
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
    until(&mut app, "Lan is told", || sent(&network, "see_snap").len() == 1)?;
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
    until(&mut app, "it is sent", || !sent(&network, "create_snap").is_empty())?;
    let asked = &sent(&network, "create_snap")[0];
    assert_eq!((&asked["p_body"], &asked["p_width"], &asked["p_height"]), (&"Xin chào".into(), &4.into(), &4.into()));
    Ok(())
}

/// What is left of the pile beside the conversations once it was put away.
const BRING_BACK: &str = "role:button[Hiện lại ảnh nhanh]";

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
    app.wait_for(BRING_BACK)?;
    // A new one brings it back.
    let newest = NEWER.replace("000000000024", "000000000025").replace("T13:00", "T14:00").replace("Mới tinh", "Vừa xong");
    *list.lock().unwrap() = format!("[{newest},{NEWER},{ONE}]");
    app.open_with_url("chatwave://snaps/00000000-0000-4000-8000-000000000025")?;
    app.wait_for("text:Vừa xong")?;
    app.back()?;
    pile(&mut app)?;
    app.wait_for_gone(BRING_BACK, SOON)
}

#[test]
fn what_was_put_away_beside_the_conversations_is_a_press_away() -> Result<(), String> {
    let (mut app, _) = with_news(&format!("{NEWER},{ONE}"));
    let there = pile(&mut app)?;
    assert_eq!(app.screen().count(BRING_BACK)?, 0);
    // More than once.
    for _ in 0..2 {
        app.drag(&there, point(px(80.0), px(0.0)), DragOptions::default())?;
        app.wait_for_gone(&there, SOON)?;
        // Nor is that over what is searched for.
        app.type_text("text:Tìm kiếm", "Lan")?;
        app.wait_for_gone(BRING_BACK, SOON)?;
        app.back()?;
        app.press(BRING_BACK)?;
        app.wait_for_gone(BRING_BACK, SOON)?;
        app.wait_for(&there)?;
        app.settle();
    }
    app.press(&there)?;
    app.wait_for("text:Mới tinh")
}

#[test]
fn a_camera_waits_beside_the_conversations_without_new_pictures() -> Result<(), String> {
    let (mut app, _) = with_news(OWN);
    app.wait_for("Lan")?;
    app.press("role:button[Chụp cho bạn bè]")?;
    app.wait_for(SHOOT)?;
    // Those that are there already are a press away.
    app.press("role:button[Ảnh nhanh đã có]")?;
    app.wait_for("text:2/3 người đã xem 🔥")?;
    app.back()?;
    app.back()?;
    app.drag("role:button[Chụp cho bạn bè]", point(px(80.0), px(0.0)), DragOptions::default())?;
    app.wait_for_gone("role:button[Chụp cho bạn bè]", SOON)?;
    app.press(BRING_BACK)?;
    app.settle();
    app.press("role:button[Chụp cho bạn bè]")?;
    app.wait_for(SHOOT)
}

#[test]
fn a_picture_is_gone_once_it_was_seen() -> Result<(), String> {
    let folder = Folder::new();
    let all = format!("[{NEWER},{ONE},{OWN}]");
    let (mut app, network) = with_folder(&folder, &[
        ("POST /rest/v1/rpc/list_snaps", 200, &all),
        // The server does not learn it.
        ("POST /rest/v1/rpc/see_snap", 503, "{}"),
    ]);
    app.wait_for("role:button[Xem ảnh nhanh, 2 ảnh mới]")?;
    app.press("role:button[Xem ảnh nhanh, 2 ảnh mới]")?;
    app.wait_for("text:Mới tinh")?;
    until(&mut app, "it is seen", || sent(&network, "see_snap").len() == 1)?;
    // While the page is open one can go back to it.
    app.drag("text:Mới tinh", point(px(-250.0), px(0.0)), DragOptions::default())?;
    app.settle();
    app.drag("label:Ảnh của Lan: Biển đây", point(px(250.0), px(0.0)), DragOptions::default())?;
    app.settle();
    app.wait_for("label:Ảnh của Minh: Mới tinh")?;
    app.back()?;
    app.wait_for_gone("text:Mới tinh", SOON)?;
    let told = sent(&network, "see_snap").len();
    // The list says that it is new, but the device knows better, and says so again.
    app.open_with_url("chatwave://snaps")?;
    until(&mut app, "it is told again", || sent(&network, "see_snap").len() > told)?;
    app.settle();
    assert_eq!(app.screen().count("text:Mới tinh")?, 0);
    let kept = std::fs::read_dir(folder.0.join("media")).unwrap().flatten();
    assert!(!kept.map(|file| file.file_name()).any(|name| name == "00000000-0000-4000-8000-000000000024"), "its file is deleted");
    Ok(())
}

#[test]
fn one_seen_on_another_device_does_not_show() -> Result<(), String> {
    let (mut app, _) = with_news(&format!("{},{OWN}", ONE.replace(r#""seen":false"#, r#""seen":true"#)));
    app.wait_for("Lan")?;
    app.open_with_url("chatwave://snaps")?;
    app.wait_for("text:2/3 người đã xem 🔥")?;
    app.settle();
    assert_eq!(app.screen().count("text:Biển đây")?, 0);
    Ok(())
}

#[test]
fn the_grid_covers_what_was_not_seen() -> Result<(), String> {
    let (mut app, _) = with_news(&format!("{NEWER},{ONE}"));
    app.wait_for("Lan")?;
    app.open_with_url("chatwave://snaps")?;
    app.wait_for("text:Mới tinh")?;
    app.press("role:button[Xem tất cả]")?;
    let lans = format!("role:button[Ảnh của Lan, {}, chưa xem]", crate::ui::moment("2026-12-28T11:00:00+00:00"));
    app.press(&lans)?;
    app.wait_for("label:Ảnh của Lan: Biển đây")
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
