//! Posts on people's pages.

use super::*;

const MINE: &str = r#"[{"id":"00000000-0000-4000-8000-000000000001","author_id":"me","body":"Bài đầu tiên","pictures":[],"audience":"me","created_at":"2026-12-28T10:00:00+00:00","edited_at":null,"likes":0,"liked":false,"comments":0}]"#;
const LANS: &str = r#"[{"id":"00000000-0000-4000-8000-000000000002","author_id":"u2","body":"Đi biển vui quá https://wave.vn/bien","pictures":[],"audience":"friends","created_at":"2026-12-28T10:00:00+00:00","edited_at":"2026-12-28T11:00:00+00:00","likes":4,"liked":false,"comments":1}]"#;
const COMMENTS: &str = r#"[{"id":"k1","body":"Đẹp quá!","created_at":"2026-12-28T10:05:00+00:00","author_id":"u3","username":"minh","display_name":"Minh","avatar_path":null}]"#;
const LAN: &str = r#"[{"id":"u2","username":"lan","display_name":"Lan","avatar_path":null}]"#;
const ME: &str = r#"[{"id":"me","username":"toi","display_name":"Tôi","avatar_path":null}]"#;
const WHO_LAN: (&str, u16, &str) = ("GET /rest/v1/profiles*eq.u2", 200, LAN);
const WHO_ME: (&str, u16, &str) = ("GET /rest/v1/profiles*eq.me", 200, ME);

fn my_page(app: &mut Headless) -> Result<(), String> {
    app.wait_for("Lan")?;
    open_tab(app, ACCOUNT)?;
    app.press("role:button[Trang cá nhân]")
}

fn lans_page(app: &mut Headless) -> Result<(), String> {
    app.wait_for("Lan")?;
    open_tab(app, FRIENDS_TAB)?;
    app.press("Trang của Lan")
}

#[test]
fn a_post_with_a_picture_is_written() -> Result<(), String> {
    let folder = Folder::new();
    let mut app = launch_with(signed_in(), &[
        LIST, FRIENDS, WHO_ME,
        ("POST /rest/v1/rpc/list_posts", 200, MINE),
        ("POST /storage/v1/object/chat-media/me/*", 200, "{}"),
        ("POST /rest/v1/rpc/create_post", 204, ""),
    ], Some(&folder));
    my_page(&mut app)?;
    app.wait_for("Bài đầu tiên")?;
    app.press("role:button[Đăng bài]")?;
    app.press("Thêm ảnh")?;
    app.wait_for("Bỏ ảnh này")?;
    app.type_text("text:Bạn đang nghĩ gì?", "Xin chào")?;
    app.press("role:button[Đăng]")?;
    app.wait_for_gone("role:button[Đăng]", SOON)?;
    app.wait_for("Bài đầu tiên")?;
    // It is on the page now, and its picture stays.
    assert_eq!(folder.files(), 1);
    Ok(())
}

#[test]
fn a_post_that_fails_stays_to_be_tried_again() -> Result<(), String> {
    let folder = Folder::new();
    let mut app = launch_with(signed_in(), &[
        LIST, FRIENDS, WHO_ME,
        ("POST /rest/v1/rpc/list_posts", 200, "[]"),
        ("POST /storage/v1/object/chat-media/me/*", 200, "{}"),
        ("POST /rest/v1/rpc/create_post", 503, "{}"),
    ], Some(&folder));
    my_page(&mut app)?;
    app.wait_for("Bạn chưa đăng bài nào.")?;
    app.press("role:button[Đăng bài]")?;
    app.press("Thêm ảnh")?;
    app.wait_for("Bỏ ảnh này")?;
    app.press("role:button[Đăng]")?;
    app.wait_for("Máy chủ từ chối yêu cầu.")?;
    app.wait_for("Bỏ ảnh này")?;
    // Given up: nothing is left on the device.
    app.back()?;
    app.wait_for_gone("Bỏ ảnh này", SOON)?;
    assert_eq!(folder.files(), 0);
    Ok(())
}

#[test]
fn a_friends_post_is_liked_and_commented() -> Result<(), String> {
    let mut app = start(true, &[
        LIST, FRIENDS, WHO_LAN,
        ("POST /rest/v1/rpc/list_posts", 200, LANS),
        ("POST /rest/v1/rpc/like_post", 204, ""),
        ("POST /rest/v1/rpc/post_comments", 200, COMMENTS),
        ("POST /rest/v1/rpc/comment_post", 204, ""),
    ]);
    lans_page(&mut app)?;
    app.press("role:button[Thích, 4 lượt thích]")?;
    app.wait_for("role:button[Bỏ thích, 5 lượt thích]")?;
    assert!(!app.shows("Đăng bài"));
    app.press("role:button[Bình luận, 1]")?;
    app.wait_for("Đẹp quá!")?;
    app.type_text("text:Viết bình luận", "Thích ghê")?;
    app.press("role:button[Gửi]")?;
    app.wait_for("text:Viết bình luận")
}

#[test]
fn a_like_that_is_refused_is_taken_back() -> Result<(), String> {
    let mut app = start(true, &[
        LIST, FRIENDS, WHO_LAN,
        ("POST /rest/v1/rpc/list_posts", 200, LANS),
        ("POST /rest/v1/rpc/like_post", 400, r#"{"code":"CW005"}"#),
    ]);
    lans_page(&mut app)?;
    app.press("role:button[Thích, 4 lượt thích]")?;
    app.wait_for("Không tìm thấy, hoặc bạn không còn quyền.")?;
    app.wait_for("role:button[Thích, 4 lượt thích]")
}

#[test]
fn a_post_is_changed_and_deleted() -> Result<(), String> {
    let mut app = start(true, &[
        LIST, FRIENDS, WHO_ME,
        ("POST /rest/v1/rpc/list_posts", 200, MINE),
        ("POST /rest/v1/rpc/edit_post", 204, ""),
        ("POST /rest/v1/rpc/delete_post", 204, ""),
    ]);
    my_page(&mut app)?;
    app.wait_for("Bài đầu tiên")?;
    choose(&mut app, "Sửa bài đăng");
    app.press("role:button[Tùy chọn bài đăng]")?;
    app.wait_for("Chỉ bạn thấy bài này.")?;
    app.press("role:button[Lưu]")?;
    app.wait_for_gone("role:button[Lưu]", SOON)?;
    let mut asked = 0;
    app.on_dialog(move |_| {
        asked += 1;
        DialogAnswer::Press(if asked == 1 { "Xóa bài đăng" } else { "Xóa" }.to_owned())
    });
    app.press("role:button[Tùy chọn bài đăng]")?;
    app.wait_for("Bạn chưa đăng bài nào.")
}

#[test]
fn deleting_a_post_closes_its_page() -> Result<(), String> {
    let mut app = start(true, &[
        LIST, FRIENDS, WHO_ME,
        ("POST /rest/v1/rpc/list_posts", 200, MINE),
        ("POST /rest/v1/rpc/post_comments", 200, "[]"),
        ("POST /rest/v1/rpc/delete_post", 204, ""),
    ]);
    my_page(&mut app)?;
    app.wait_for("Bài đầu tiên")?;
    app.press("role:button[Bình luận, 0]")?;
    app.wait_for("Chưa có bình luận nào.")?;
    let mut asked = 0;
    app.on_dialog(move |_| {
        asked += 1;
        DialogAnswer::Press(if asked == 1 { "Xóa bài đăng" } else { "Xóa" }.to_owned())
    });
    app.press("role:button[Tùy chọn bài đăng]")?;
    app.wait_for("Bạn chưa đăng bài nào.")?;
    app.wait_for_gone("Bài đăng này không còn.", SOON)
}

#[test]
fn a_post_is_reported() -> Result<(), String> {
    let mut app = start(true, &[
        LIST, FRIENDS, WHO_LAN,
        ("POST /rest/v1/rpc/list_posts", 200, LANS),
        ("POST /rest/v1/rpc/report_post", 400, r#"{"code":"CW016"}"#),
    ]);
    lans_page(&mut app)?;
    app.wait_for("role:button[Tùy chọn bài đăng]")?;
    let mut asked = 0;
    app.on_dialog(move |_| {
        asked += 1;
        DialogAnswer::Press(if asked == 1 { "Báo cáo bài đăng" } else { "Spam, quảng cáo" }.to_owned())
    });
    app.press("role:button[Tùy chọn bài đăng]")?;
    app.wait_for("Bạn đã gửi quá nhiều báo cáo hôm nay. Thử lại vào ngày mai.")
}

#[test]
fn the_feed_leads_to_posts_and_people() -> Result<(), String> {
    let both = format!("[{},{}]", LANS.trim_matches(['[', ']']), MINE.trim_matches(['[', ']']));
    let mut app = start(true, &[
        LIST, FRIENDS, WHO_ME, WHO_LAN,
        ("POST /rest/v1/rpc/list_feed", 200, &both),
        ("POST /rest/v1/rpc/list_posts", 200, LANS),
        ("POST /rest/v1/rpc/delete_post", 204, ""),
    ]);
    app.wait_for("Lan")?;
    open_tab(&mut app, FEED)?;
    app.wait_for("Bài đầu tiên")?;
    app.wait_for("role:button[Thích, 4 lượt thích]")?;
    app.press("Trang của Lan")?;
    app.wait_for("text:@lan")?;
    app.back()?;
    // The user's own is the second.
    let mut asked = 0;
    app.on_dialog(move |_| {
        asked += 1;
        DialogAnswer::Press(if asked == 1 { "Xóa bài đăng" } else { "Xóa" }.to_owned())
    });
    app.press("role:button[Tùy chọn bài đăng] >> nth=1")?;
    app.wait_for_gone("Bài đầu tiên", SOON)?;
    app.wait_for("role:button[Thích, 4 lượt thích]")
}

#[test]
fn an_empty_feed_says_what_to_do() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, WHO_ME, ("POST /rest/v1/rpc/list_feed", 200, "[]")]);
    app.wait_for("Lan")?;
    open_tab(&mut app, FEED)?;
    app.wait_for("Chưa có bài đăng nào. Đăng bài đầu tiên, hoặc kết bạn để thấy bài của họ.")?;
    app.press("role:button[Đăng bài]")?;
    app.wait_for("Bạn bè xem được")
}

#[test]
fn pulling_the_feed_down_loads_it_again() -> Result<(), String> {
    let routes = [LIST, FRIENDS, WHO_ME, ("POST /rest/v1/rpc/list_feed", 200, MINE)];
    let network = Arc::new(StubNetwork::new(routes.map(|(route, status, body)| on_server(route, answer(status, body)))));
    let mut app = launch_against(Os::Android, signed_in(), network.clone(), None);
    app.wait_for("Lan")?;
    open_tab(&mut app, FEED)?;
    app.wait_for("Bài đầu tiên")?;
    let loads = || network.requests().iter().filter(|request| request.url.ends_with("/list_feed")).count();
    let first = loads();
    // A list that still refreshes does not hear the next pull.
    for pull in 1..=2 {
        app.drag("Bài đầu tiên", point(px(0.0), px(400.0)), DragOptions::default())?;
        app.settle();
        assert_eq!(loads(), first + pull);
    }
    app.wait_for("Bài đầu tiên")
}

const ABOUT_LAN: &str = r#"[{"id":"u2","username":"lan","display_name":"Lan","avatar_path":null,"bio":"Thích đi biển","cover_path":"u2/bia"}]"#;

#[test]
fn a_friends_page_says_who_they_are_and_leads_to_the_chat() -> Result<(), String> {
    let mut app = start(true, &[
        LIST, FRIENDS, HISTORY, READ,
        ("GET /rest/v1/profiles*eq.u2", 200, ABOUT_LAN),
        ("POST /rest/v1/rpc/list_posts", 200, LANS),
    ]);
    lans_page(&mut app)?;
    app.wait_for("text:Thích đi biển")?;
    app.wait_for("role:button[Gọi]")?;
    app.wait_for("role:button[Gọi video]")?;
    // Only their own page has these.
    assert!(!app.shows("role:button[Đổi ảnh bìa]"));
    assert!(!app.shows("Thêm giới thiệu"));
    app.press("Sao chép @lan")?;
    app.wait_for("Đã sao chép")?;
    choose(&mut app, "Biệt danh và thiết lập trò chuyện");
    app.press("role:button[Thêm]")?;
    app.wait_for("Chỉ bạn thấy tên này. Để trống để dùng lại tên của họ.")?;
    app.back()?;
    app.press("role:button[Nhắn tin]")?;
    app.wait_for("role:button[Chi tiết]")?;
    // Back to the page it was opened from.
    app.back()?;
    app.wait_for("text:Thích đi biển")
}

#[test]
fn a_friend_is_removed_from_their_page() -> Result<(), String> {
    let mut app = start(true, &[
        LIST, FRIENDS, WHO_LAN,
        ("POST /rest/v1/rpc/list_posts", 200, "[]"),
        ("POST /rest/v1/rpc/remove_friend", 400, r#"{"code":"CW005"}"#),
    ]);
    lans_page(&mut app)?;
    app.wait_for("Chưa có bài đăng nào.")?;
    app.on_dialog(|_| DialogAnswer::Press("Xóa bạn".to_owned()));
    app.press("role:button[Thêm]")?;
    app.wait_for("Không tìm thấy, hoặc bạn không còn quyền.")
}

#[test]
fn a_page_shows_the_pictures_alone() -> Result<(), String> {
    let with_picture = MINE.replace(
        r#""pictures":[]"#,
        r#""pictures":[{"id":"00000000-0000-4000-8000-000000000009","width":40,"height":30}]"#,
    );
    let folder = Folder::new();
    let mut app = launch_with(signed_in(), &[
        LIST, FRIENDS, WHO_ME,
        ("POST /rest/v1/rpc/list_posts", 200, &with_picture),
        ("GET /storage/v1/object/authenticated/chat-media/me/*", 200, "picture"),
    ], Some(&folder));
    my_page(&mut app)?;
    app.wait_for("Bài đầu tiên")?;
    app.press("role:button[Ảnh]")?;
    app.wait_for("role:button[Ảnh, đang chọn]")?;
    app.wait_for_gone("Bài đầu tiên", SOON)?;
    assert!(!app.shows("Chưa có ảnh nào."));
    // Nothing but the picture gives it room to show.
    app.press("label:Ảnh")?;
    app.wait_for_gone("role:button[Ảnh, đang chọn]", SOON)?;
    app.back()?;
    app.press("role:button[Bài đăng]")?;
    app.wait_for("Bài đầu tiên")
}

#[test]
fn the_user_writes_about_themselves_and_chooses_a_cover() -> Result<(), String> {
    let mut app = start(true, &[
        LIST, FRIENDS, WHO_ME,
        ("POST /rest/v1/rpc/list_posts", 200, "[]"),
        ("POST /storage/v1/object/avatars/me/*", 200, "{}"),
        ("PATCH /rest/v1/profiles*", 204, ""),
    ]);
    my_page(&mut app)?;
    app.press("role:button[Đổi ảnh bìa]")?;
    app.settle();
    // There is one now, which can go.
    choose(&mut app, "Gỡ ảnh bìa");
    app.press("role:button[Đổi ảnh bìa]")?;
    app.settle();
    app.press("Thêm giới thiệu")?;
    app.wait_for("Hiện trên trang cá nhân. Mọi người dùng Wave đều xem được.")?;
    app.type_text("text:Vài dòng về bạn", "Yêu mèo")?;
    app.press("role:button[Lưu]")?;
    app.wait_for("Đã lưu.")
}
