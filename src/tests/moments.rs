//! Moments: what shows for 24 hours.

use super::{
    strangers::{against, sent},
    *,
};

const ONE: &str = r#"{"id":"00000000-0000-4000-8000-000000000011","author_id":"u2","body":"Đang ở biển","width":null,"height":null,"color":2,"created_at":"2026-12-28T10:00:00+00:00","seen":true,"views":0}"#;
const TWO: &str = r#"{"id":"00000000-0000-4000-8000-000000000012","author_id":"u2","body":"Trời đẹp","width":null,"height":null,"color":99,"created_at":"2026-12-28T11:00:00+00:00","seen":false,"views":0}"#;
const OWN: &str = r#"{"id":"00000000-0000-4000-8000-000000000013","author_id":"me","body":"Của tôi","width":null,"height":null,"color":0,"created_at":"2026-12-28T11:00:00+00:00","seen":true,"views":1}"#;
const VIEWERS: &str = r#"[{"user_id":"u2","display_name":"Lan","seen_at":"2026-12-28T11:30:00+00:00"}]"#;
const NO_POSTS: (&str, u16, &str) = ("POST /rest/v1/rpc/list_feed", 200, "[]");
const FEED: &str = "id:tab-feed";

#[test]
fn a_friends_new_moment_is_seen_first() -> Result<(), String> {
    let all = format!("[{ONE},{TWO}]");
    let (mut app, network) = against(&[
        LIST, FRIENDS, ME, READ, HISTORY, NO_POSTS,
        ("POST /rest/v1/rpc/list_moments", 200, &all),
        ("POST /rest/v1/rpc/see_moment", 204, ""),
    ]);
    app.wait_for("Lan")?;
    open_tab(&mut app, FEED)?;
    app.press("role:button[Khoảnh khắc: Lan, có khoảnh khắc mới]")?;
    app.wait_for("text:Trời đẹp")?;
    app.wait_until("Lan is told", SOON, |_| sent(&network, "see_moment").len() == 1)?;
    app.press("role:button[Khoảnh khắc trước]")?;
    app.wait_for("text:Đang ở biển")?;
    app.press("role:button[Khoảnh khắc sau]")?;
    app.wait_for("text:Trời đẹp")?;
    assert_eq!(sent(&network, "see_moment").len(), 1, "once is enough");
    app.press("text:Nhắn tin")?;
    app.wait_for("Khỏe không?")
}

#[test]
fn after_the_last_moment_the_feed_is_back() -> Result<(), String> {
    let all = format!("[{ONE}]");
    let mut app = start(true, &[LIST, FRIENDS, ME, NO_POSTS, ("POST /rest/v1/rpc/list_moments", 200, &all)]);
    app.wait_for("Lan")?;
    open_tab(&mut app, FEED)?;
    app.press("role:button[Khoảnh khắc: Lan]")?;
    app.wait_for("text:Đang ở biển")?;
    app.press("role:button[Khoảnh khắc sau]")?;
    app.wait_for_gone("text:Đang ở biển", SOON)?;
    app.wait_for("role:button[Đăng bài]")
}

#[test]
fn a_moment_is_published_after_a_failure() -> Result<(), String> {
    let folder = Folder::new();
    let routes = [
        LIST, FRIENDS, ME, NO_POSTS,
        ("POST /rest/v1/rpc/list_moments", 200, "[]"),
        ("POST /storage/v1/object/chat-media/me/*", 200, "{}"),
        ("POST /rest/v1/rpc/create_moment", 400, r#"{"code":"CW036","message":"too many moments"}"#),
    ];
    let routes = routes.map(|(route, status, body)| on_server(route, answer(status, body)));
    let network = Arc::new(StubNetwork::new(routes));
    let mut app = launch_against(Os::Android, signed_in(), network.clone(), Some(&folder));
    app.wait_for("Lan")?;
    open_tab(&mut app, FEED)?;
    app.press("role:button[Khoảnh khắc: Thêm mới]")?;
    assert!(app.press("role:button[Đăng]").is_err(), "nothing to publish yet");
    app.press("text:Chọn ảnh")?;
    app.wait_for("text:Bỏ ảnh")?;
    app.type_text("text:Viết gì đó…", "Xin chào")?;
    app.press("role:button[Đăng]")?;
    app.wait_for("Bạn có tối đa 30 khoảnh khắc trong 24 giờ.")?;
    let asked = sent(&network, "create_moment");
    assert_eq!((&asked[0]["p_body"], &asked[0]["p_width"], &asked[0]["p_height"]), (&"Xin chào".into(), &4.into(), &3.into()));
    assert_eq!(folder.files(), 1);
    // The page goes, and the picture that nobody saw with it.
    app.back()?;
    app.wait_until("the picture is gone", SOON, |_| folder.files() == 0)
}

#[test]
fn the_user_learns_who_saw_and_deletes() -> Result<(), String> {
    let all = format!("[{OWN}]");
    let (mut app, network) = against(&[
        LIST, FRIENDS, ME, NO_POSTS,
        ("POST /rest/v1/rpc/list_moments", 200, &all),
        ("POST /rest/v1/rpc/moment_viewers", 200, VIEWERS),
        ("POST /rest/v1/rpc/delete_moment", 204, ""),
    ]);
    app.wait_for("Lan")?;
    open_tab(&mut app, FEED)?;
    app.press("role:button[Khoảnh khắc: Của bạn]")?;
    app.press("text:1 người đã xem")?;
    app.wait_for("text:Ai đã xem")?;
    app.wait_for("text:Lan")?;
    app.back()?;
    choose(&mut app, "Xóa");
    app.press("role:button[Xóa khoảnh khắc này]")?;
    app.wait_until("it is deleted", SOON, |_| sent(&network, "delete_moment").len() == 1)?;
    app.wait_for_gone("text:Của tôi", SOON)?;
    app.wait_for("role:button[Đăng bài]")
}
