//! The user's flows on the real engine, headless, against a stubbed server.

use std::{sync::Arc, time::Duration};

use nsh_core::{
    geometry::{point, px},
    image::ImageData,
    picker::{FilePickRequest, PickFuture, PickRequest, PickedFile, PickerBackend},
    platform::{HttpBody, Os},
    url_scheme::AppLinks,
};
use nsh_engine::{EngineConfig, Root};
use nsh_testing::{DialogAnswer, DragOptions, Headless, MemoryStorage, StubNetwork, StubResponse};

mod birthdays;
mod cards;
mod carriers;
mod consent;
mod blocks;
mod bubbles;
mod clear;
mod export;
mod gallery;
mod round;
mod google;
mod group_log;
mod hidden;
mod invites;
mod kept;
mod languages;
mod labels;
mod lock;
mod members;
mod moments;
mod nearby;
mod phone;
mod picking;
mod once;
mod picture;
mod pins;
mod polls;
mod posts;
mod quick;
mod requests;
mod days;
mod safety;
mod secret;
mod slow;
mod snaps;
mod sounds;
mod sending;
mod stars;
mod stickers;
mod store;
mod styles;
mod strangers;
mod two_step;
mod usernames;
mod videos;

const SOON: Duration = Duration::from_secs(5);
const SERVER: &str = "https://test.supabase.co";
const SESSION: &str = r#"{"access_token":"t","refresh_token":"r","expires_at_ms":9e15,"user_id":"me"}"#;
const CONVERSATIONS: &str = r#"[
{"id":"c1","is_group":false,"title":"Lan","is_owner":false,"member_count":2,"peer_id":"u2","peer_read_seq":2,"last_body":"Chào bạn","last_deleted":false,"last_sender_id":"u2","last_sender_name":"Lan","last_at":"2026-12-28T10:00:00+00:00","unread":3},
{"id":"g1","is_group":true,"title":"Nhóm Hè","is_owner":true,"member_count":2,"peer_id":null,"peer_read_seq":null,"last_body":"Đi đâu?","last_deleted":false,"last_sender_id":"u2","last_sender_name":"Lan","last_at":"2026-12-28T09:00:00+00:00","unread":0}]"#;
const PEOPLE: &str = r#"[{"id":"u2","username":"lan","display_name":"Lan","state":"friend"},{"id":"u3","username":"minh","display_name":"Minh","state":"incoming"}]"#;
const MEMBERS: &str = r#"[{"is_owner":true,"profile":{"id":"me","username":"toi","display_name":"Tôi"}},{"is_owner":false,"profile":{"id":"u2","username":"lan","display_name":"Lan"}}]"#;
const MESSAGES: &str = r#"[{"id":"m1","seq":1,"conversation_id":"c1","sender_id":"u2","body":"Khỏe không?","created_at":"2026-12-28T10:00:00+00:00"}]"#;

fn answer(status: u16, body: &str) -> StubResponse {
    let mut response = StubResponse::default();
    response.status = status;
    response.body = body.as_bytes().to_vec();
    response
}

fn start(session: bool, routes: &[(&str, u16, &str)]) -> Headless {
    launch(MemoryStorage::new(session.then(|| ("session".to_owned(), SESSION.to_owned()))), routes)
}

/// Starts the app over what an earlier run left in `storage`.
fn launch(storage: Arc<MemoryStorage>, routes: &[(&str, u16, &str)]) -> Headless {
    launch_with(storage, routes, None)
}

/// A folder of its own for the app's files, removed at the end.
struct Folder(std::path::PathBuf);

impl Folder {
    fn new() -> Self {
        let folder = std::env::temp_dir().join(format!("chatwave-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    fn files(&self) -> usize {
        std::fs::read_dir(self.0.join("media")).map_or(0, Iterator::count)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The user always picks the same file of a kind.
struct Picks;

impl PickerBackend for Picks {
    fn pick_images(&self, _: PickRequest) -> PickFuture {
        let file = PickedFile::new("a.jpg", "image/jpeg", ImageData::new(nsh_core::image::rgba_png(4, 3, &[200; 48])));
        Box::pin(std::future::ready(vec![file]))
    }

    fn pick_files(&self, request: FilePickRequest) -> PickFuture {
        let music = request.filters.iter().any(|filter| filter.extensions.iter().any(|of| of == "mp3"));
        let (name, mime) = if music { ("Hạ trắng.mp3", "audio/mpeg") } else { ("cv.pdf", "application/pdf") };
        let file = PickedFile::new(name, mime, ImageData::new(b"document".to_vec()));
        Box::pin(std::future::ready(vec![file]))
    }
}

/// As [`launch`], with files kept in `folder`.
fn launch_with(storage: Arc<MemoryStorage>, routes: &[(&str, u16, &str)], folder: Option<&Folder>) -> Headless {
    launch_on(Os::Android, storage, routes, folder)
}

fn launch_on(os: Os, storage: Arc<MemoryStorage>, routes: &[(&str, u16, &str)], folder: Option<&Folder>) -> Headless {
    let routes = routes.iter().map(|(route, status, body)| on_server(route, answer(*status, body)));
    launch_against(os, storage, Arc::new(StubNetwork::new(routes)), folder)
}

fn on_server(route: &str, answer: StubResponse) -> (String, StubResponse) {
    let (method, path) = route.split_once(' ').unwrap();
    (format!("{method} {SERVER}{path}"), answer)
}

fn launch_against(
    os: Os,
    storage: Arc<MemoryStorage>,
    network: Arc<StubNetwork>,
    folder: Option<&Folder>,
) -> Headless {
    let first = match storage.entries() {
        // The lock hides the pages.
        kept if kept.contains_key("lock") => "Nhập mã PIN",
        kept if kept.get("language").is_some_and(|code| code == "en") => "New group",
        kept if kept.contains_key("session") => "Tạo nhóm",
        _ => "Wave",
    };
    let mut config = EngineConfig {
        network: Some(network),
        storage: Some(storage),
        data_dir: folder.map(|folder| folder.0.clone()),
        picker: Some(Arc::new(Picks)),
        // As `fileTypes` of nsh.json has it.
        ..EngineConfig::new(Root::of::<crate::App>().links(AppLinks::new(vec!["file".to_owned(), "chatwave".to_owned()], Vec::new())))
    };
    config.environment.os = os;
    let mut app = Headless::start(config).unwrap();
    // The first frame.
    app.wait_for(first).unwrap();
    app
}

const CHATS: &str = "id:tab-chats";
const FEED: &str = "id:tab-feed";
const FRIENDS_TAB: &str = "id:tab-friends";
const ACCOUNT: &str = "id:tab-account";

/// Chooses a tab of the bar under the pages.
fn open_tab(app: &mut Headless, tab: &str) -> Result<(), String> {
    app.press(tab)
}

const LIST: (&str, u16, &str) = ("POST /rest/v1/rpc/list_conversations", 200, CONVERSATIONS);
const FRIENDS: (&str, u16, &str) = ("POST /rest/v1/rpc/list_people", 200, PEOPLE);
const READ: (&str, u16, &str) = ("POST /rest/v1/rpc/mark_read", 204, "");
const IN_GROUP: (&str, u16, &str) = ("GET /rest/v1/conversation_members*", 200, MEMBERS);
const HISTORY: (&str, u16, &str) = ("GET /rest/v1/messages*", 200, MESSAGES);

#[test]
fn signing_in_shows_the_conversations() -> Result<(), String> {
    let token = r#"{"access_token":"t","refresh_token":"r","expires_in":3600,"user":{"id":"me"}}"#;
    let mut app = start(false, &[("POST /auth/v1/token?grant_type=password", 200, token), LIST, FRIENDS]);
    app.wait_for("role:button[Đăng nhập]")?;
    app.type_text("text:Email hoặc số điện thoại", "a@b.vn")?;
    app.type_text("text:Mật khẩu", "matkhau123")?;
    app.press("role:button[Đăng nhập]")?;
    app.wait_for("Lan")?;
    app.wait_for("Chào bạn")?;
    Ok(())
}

#[test]
fn a_wrong_password_is_explained() -> Result<(), String> {
    let refused = r#"{"code":400,"error_code":"invalid_credentials","msg":"Invalid login credentials"}"#;
    let mut app = start(false, &[("POST /auth/v1/token?grant_type=password", 400, refused)]);
    app.type_text("text:Email hoặc số điện thoại", "a@b.vn")?;
    app.type_text("text:Mật khẩu", "sai")?;
    app.press("role:button[Đăng nhập]")?;
    app.wait_for("Email, số điện thoại hoặc mật khẩu không đúng.")
}

/// Ticks the box of the privacy policy.
fn agree(app: &mut Headless) -> Result<(), String> {
    app.press(&format!("role:checkbox[{}]", crate::pages::AGREE))
}

#[test]
fn a_new_account_needs_a_name_to_show() -> Result<(), String> {
    let token = r#"{"access_token":"t","refresh_token":"r","expires_in":3600,"user":{"id":"me"}}"#;
    let mut app = start(false, &[("POST /auth/v1/signup", 200, token), LIST, FRIENDS]);
    app.press("Chưa có tài khoản")?;
    app.type_text("text:Email hoặc số điện thoại", "a@b.vn")?;
    app.type_text("text:Mật khẩu", "matkhau123")?;
    app.press("role:button[Tạo tài khoản]")?;
    app.wait_for("Nhập tên hiển thị, ví dụ Nguyễn Văn A.")?;
    app.type_text("text:Tên hiển thị (ví dụ: Nguyễn Văn A)", "Nguyễn Văn A")?;
    agree(&mut app)?;
    app.press("role:button[Tạo tài khoản]")?;
    app.wait_for("Lan")
}

#[test]
fn a_message_is_sent_and_back_returns_to_the_list() -> Result<(), String> {
    let stored = r#"{"id":"m2","seq":2,"conversation_id":"c1","sender_id":"me","body":"Mình khỏe","created_at":"2026-12-28T10:01:00+00:00"}"#;
    let mut app = start(true, &[LIST, FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/send_message", 200, stored)]);
    app.wait_for("Lan")?;
    app.press("Lan")?;
    app.wait_for("Khỏe không?")?;
    app.type_text("text:Nhắn tin", "Mình khỏe")?;
    app.press("role:button[Gửi]")?;
    app.wait_for("Mình khỏe")?;
    app.back()?;
    app.wait_for("text:Bạn: Mình khỏe")
}

#[test]
fn a_message_that_cannot_be_sent_offers_a_retry() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/send_message", 403, "{}")]);
    app.wait_for("Lan")?;
    app.press("Lan")?;
    app.wait_for("Khỏe không?")?;
    app.type_text("text:Nhắn tin", "Alo")?;
    app.press("role:button[Gửi]")?;
    app.wait_for("Chưa gửi được. Chạm để gửi lại.")?;
    assert!(app.shows("Alo"));
    Ok(())
}

#[test]
fn the_list_shows_unread_and_opening_reads_it() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, READ, HISTORY]);
    app.wait_for("text:3")?;
    app.wait_for("text:Lan: Đi đâu?")?;
    app.press("Chào bạn")?;
    app.wait_for("Khỏe không?")?;
    app.back()?;
    app.wait_for_gone("text:3", SOON)
}

#[test]
fn a_request_is_answered_and_a_friend_opens_a_chat() -> Result<(), String> {
    let mut app = start(true, &[
        LIST,
        FRIENDS,
        READ,
        HISTORY,
        ("POST /rest/v1/rpc/add_friend", 204, ""),
        ("POST /rest/v1/rpc/start_direct_chat", 200, "\"c1\""),
    ]);
    open_tab(&mut app, FRIENDS_TAB)?;
    app.wait_for("Minh")?;
    app.press("role:button[Đồng ý]")?;
    app.press("role:button[Nhắn tin]")?;
    app.wait_for("Khỏe không?")
}

#[test]
fn asking_a_stranger_who_blocked_is_explained() -> Result<(), String> {
    let found = r#"[{"id":"u9","username":"hoa","display_name":"Hoa"}]"#;
    let mut app = start(true, &[
        LIST,
        FRIENDS,
        ("GET /rest/v1/profiles*", 200, found),
        ("POST /rest/v1/rpc/add_friend", 400, r#"{"code":"CW002"}"#),
    ]);
    open_tab(&mut app, FRIENDS_TAB)?;
    app.type_text("text:Tên người dùng hoặc số điện thoại", "hoa")?;
    app.wait_for("@hoa")?;
    app.press("role:button[Kết bạn]")?;
    app.wait_for("Không thể kết bạn với người này.")
}

#[test]
fn a_group_is_made_from_friends() -> Result<(), String> {
    let mut app = start(true, &[
        LIST,
        FRIENDS,
        HISTORY,
        IN_GROUP,
        ("POST /rest/v1/rpc/create_group", 200, "\"g1\""),
    ]);
    app.wait_for("Lan")?;
    app.press("role:button[Tạo nhóm]")?;
    app.type_text("text:Tên nhóm", "Nhóm Hè")?;
    // A request is not a friend yet.
    assert!(!app.shows("Minh"));
    app.press("text:Lan")?;
    app.wait_for("text:Chọn bạn bè (1)")?;
    app.press("role:button[Tạo nhóm]")?;
    app.wait_for("Khỏe không?")
}

#[test]
fn the_owner_sees_members_and_can_remove_them() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, HISTORY, IN_GROUP]);
    app.wait_for("Nhóm Hè")?;
    app.press("Nhóm Hè")?;
    app.wait_for("Khỏe không?")?;
    app.press("role:button[Chi tiết]")?;
    app.wait_for("text:Thành viên (2)")?;
    assert!(!app.shows("Lan"), "they are on a page of their own");
    app.press("role:button[Thành viên (2)]")?;
    app.wait_for("text:trưởng nhóm · @toi")?;
    assert_eq!(app.screen().count("role:button[Quản lý]")?, 1);
    Ok(())
}

/// The group with `more` said of it, the user not being its owner.
fn as_member(more: &str) -> String {
    CONVERSATIONS.replace(r#""title":"Nhóm Hè","is_owner":true"#, &format!(r#""title":"Nhóm Hè","is_owner":false,{more}"#))
}

fn open_group(app: &mut Headless) -> Result<(), String> {
    app.wait_for("Nhóm Hè")?;
    app.press("Nhóm Hè")?;
    app.wait_for("Khỏe không?")
}

#[test]
fn a_member_sees_the_group_but_cannot_change_it() -> Result<(), String> {
    let list = as_member(r#""description":"Đi biển tháng 7","members_add":false,"members_write":false,"members_edit":false"#);
    let mut app = start(true, &[("POST /rest/v1/rpc/list_conversations", 200, &list), FRIENDS, HISTORY, IN_GROUP]);
    open_group(&mut app)?;
    app.wait_for("Chỉ trưởng nhóm và phó nhóm được nhắn tin.")?;
    app.press("role:button[Chi tiết]")?;
    app.wait_for("Đi biển tháng 7")?;
    app.wait_for("text:Thành viên (2)")?;
    for hidden in ["Lưu", "Link mời", "Quản lý", "Thêm người", "Giải tán nhóm", "Chọn ảnh nhóm", "Nhắn tin"] {
        assert!(!app.shows(hidden), "{hidden}");
    }
    app.wait_for("role:button[Rời nhóm]")?;
    app.press("role:button[Thành viên (2)]")?;
    app.wait_for("text:trưởng nhóm · @toi")?;
    assert_eq!(app.screen().count("role:button[Thêm người]")? + app.screen().count("role:button[Quản lý]")?, 0);
    Ok(())
}

#[test]
fn an_admin_manages_only_ordinary_members() -> Result<(), String> {
    let list = as_member(r#""is_admin":true,"members_write":false"#);
    let members = r#"[{"is_owner":false,"is_admin":true,"profile":{"id":"me","username":"toi","display_name":"Tôi"}},{"is_owner":false,"is_admin":true,"profile":{"id":"u4","username":"hoa","display_name":"Hoa"}},{"is_owner":true,"profile":{"id":"u2","username":"lan","display_name":"Lan"}},{"is_owner":false,"profile":{"id":"u3","username":"minh","display_name":"Minh"}}]"#;
    let mut app = start(true, &[
        ("POST /rest/v1/rpc/list_conversations", 200, &list),
        FRIENDS,
        HISTORY,
        ("GET /rest/v1/conversation_members*", 200, members),
    ]);
    open_group(&mut app)?;
    app.wait_for("text:Nhắn tin")?;
    app.press("role:button[Chi tiết]")?;
    app.wait_for("Lưu")?;
    assert!(!app.shows("Giải tán nhóm") && !app.shows("Thành viên được phép"));
    app.press("role:button[Thành viên (4)]")?;
    app.wait_for("text:phó nhóm · @hoa")?;
    app.wait_for("text:trưởng nhóm · @lan")?;
    assert_eq!(app.screen().count("role:button[Quản lý]")?, 1);
    Ok(())
}

#[test]
fn the_owner_changes_the_rules_and_a_refusal_is_explained() -> Result<(), String> {
    let mut app = start(true, &[
        LIST,
        FRIENDS,
        HISTORY,
        IN_GROUP,
        ("POST /rest/v1/rpc/set_group_admin", 400, r#"{"code":"CW003"}"#),
        ("POST /rest/v1/rpc/set_group_rules", 400, r#"{"code":"CW009"}"#),
    ]);
    open_group(&mut app)?;
    app.press("role:button[Chi tiết]")?;
    app.wait_for("Thành viên được phép")?;
    app.press("role:button[Thành viên (2)]")?;
    choose(&mut app, "Chọn làm phó nhóm");
    app.press("role:button[Quản lý]")?;
    app.wait_for("Chỉ trưởng nhóm làm được việc này.")?;
    app.back()?;
    app.press("role:switch[Thêm người]")?;
    app.wait_for("Trưởng nhóm chưa cho thành viên làm việc này.")
}

#[test]
fn the_owner_lets_one_member_edit_the_group() -> Result<(), String> {
    let routes = [LIST, FRIENDS, HISTORY, IN_GROUP, ("POST /rest/v1/rpc/set_member_rights", 204, "")];
    let network = Arc::new(StubNetwork::new(routes.map(|(route, status, body)| on_server(route, answer(status, body)))));
    let mut app = launch_against(Os::Android, signed_in(), network.clone(), None);
    open_group(&mut app)?;
    app.press("role:button[Chi tiết]")?;
    app.wait_for("Muốn khác cho một người, mở Thành viên rồi bấm Quản lý cạnh tên người đó.")?;
    app.press("role:button[Thành viên (2)]")?;
    choose(&mut app, "Cho sửa nhóm");
    app.press("role:button[Quản lý]")?;
    app.settle();
    // Members may add people already: that is there to be taken away.
    choose(&mut app, "Không cho thêm người");
    app.press("role:button[Quản lý]")?;
    app.settle();
    let asked: Vec<serde_json::Value> = network
        .requests()
        .iter()
        .filter(|request| request.url.ends_with("/set_member_rights"))
        .filter_map(|request| match &request.body {
            HttpBody::Bytes(body) => serde_json::from_slice(body).ok(),
            _ => None,
        })
        .collect();
    let ask = |add: Option<bool>, edit: Option<bool>| {
        serde_json::json!({ "p_conversation_id": "g1", "p_user_id": "u2", "p_add": add, "p_edit": edit })
    };
    assert_eq!(asked, [ask(None, Some(true)), ask(Some(false), None)]);
    Ok(())
}

#[test]
fn a_members_own_rights_come_before_the_rules() -> Result<(), String> {
    let list = as_member(r#""members_add":true,"members_edit":false,"may_add":false,"may_edit":true"#);
    let members = r#"[{"is_owner":true,"profile":{"id":"u2","username":"lan","display_name":"Lan"}},{"is_owner":false,"may_add":false,"may_edit":true,"profile":{"id":"me","username":"toi","display_name":"Tôi"}},{"is_owner":false,"may_add":true,"may_edit":false,"profile":{"id":"u3","username":"minh","display_name":"Minh"}}]"#;
    let mut app = start(true, &[
        ("POST /rest/v1/rpc/list_conversations", 200, &list),
        FRIENDS,
        HISTORY,
        ("GET /rest/v1/conversation_members*", 200, members),
    ]);
    open_group(&mut app)?;
    app.press("role:button[Chi tiết]")?;
    app.wait_for("Lưu")?;
    assert!(!app.shows("Link mời"));
    app.press("role:button[Thành viên (3)]")?;
    app.wait_for("text:bạn · @toi")?;
    app.wait_for("text:Không được thêm người · Được sửa nhóm")?;
    // As the rules say: nothing to tell.
    app.wait_for("text:@minh")?;
    assert!(!app.shows("text:Được thêm người") && !app.shows("text:Không được sửa nhóm"));
    assert_eq!(app.screen().count("role:button[Thêm người]")?, 0);
    assert!(!app.shows("Quản lý"));
    Ok(())
}

#[test]
fn dissolving_a_group_asks_first() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, HISTORY, IN_GROUP, ("POST /rest/v1/rpc/dissolve_group", 400, r#"{"code":"CW005"}"#)]);
    open_group(&mut app)?;
    app.press("role:button[Chi tiết]")?;
    app.wait_for("text:Thành viên (2)")?;
    choose(&mut app, "Hủy");
    app.press("role:button[Giải tán nhóm]")?;
    app.settle();
    assert!(!app.shows("Không tìm thấy, hoặc bạn không còn quyền."));
    choose(&mut app, "Giải tán");
    app.press("role:button[Giải tán nhóm]")?;
    app.wait_for("Không tìm thấy, hoặc bạn không còn quyền.")
}

#[test]
fn lines_about_the_group_and_its_pinned_message_show() -> Result<(), String> {
    let list = CONVERSATIONS
        .replace(r#""last_body":"Đi đâu?""#, r#""last_event":true,"pinned_id":"m1","last_body":"đã ghim một tin nhắn""#);
    let messages = r#"[{"id":"m2","seq":2,"conversation_id":"g1","sender_id":"u2","body":"đã ghim một tin nhắn","is_event":true,"created_at":"2026-12-28T10:01:00+00:00","sender":{"display_name":"Lan"}},{"id":"m1","seq":1,"conversation_id":"g1","sender_id":"u2","body":"Khỏe không?","created_at":"2026-12-28T10:00:00+00:00","sender":{"display_name":"Lan"}}]"#;
    let mut app = start(true, &[
        ("POST /rest/v1/rpc/list_conversations", 200, &list),
        FRIENDS,
        IN_GROUP,
        ("GET /rest/v1/messages*", 200, messages),
    ]);
    app.wait_for("text:Lan đã ghim một tin nhắn")?;
    open_group(&mut app)?;
    app.wait_for("text:Lan đã ghim một tin nhắn")?;
    app.wait_for("text:Lan: Khỏe không?")
}

#[test]
fn the_files_of_a_conversation_are_listed() -> Result<(), String> {
    let file = r#"[{"id":"m5","seq":5,"conversation_id":"c1","sender_id":"u2","body":"","created_at":"2026-12-28T10:00:00+00:00","attachment":{"kind":"file","path":"c1/m5","name":"cv.pdf","size":2048,"mime":"application/pdf"},"sender":{"display_name":"Lan"}}]"#;
    let mut app = start(true, &[LIST, FRIENDS, READ, ("GET /rest/v1/messages*eq.file*", 200, file), ("GET /rest/v1/messages*eq.image*", 200, "[]"), ("GET /rest/v1/messages*eq.voice*", 200, "[]"), HISTORY, ("POST /rest/v1/rpc/files_summary", 200, r#"[{"kind":"file","files":12,"bytes":2097152}]"#)]);
    open_lan(&mut app)?;
    app.press("role:button[Chi tiết]")?;
    app.wait_for("text:12 · 2,0 MB")?;
    assert_eq!(app.screen().count("text:0")?, 2);
    app.press("text:12 · 2,0 MB")?;
    app.wait_for("text:cv.pdf")?;
    app.press("role:button[Ảnh]")?;
    app.wait_for("Chưa có ảnh nào.")?;
    app.press("role:button[Tin thoại]")?;
    app.wait_for("Chưa có tin thoại nào.")
}

/// Answers every dialog with the button that says `label`.
fn choose(app: &mut Headless, label: &'static str) {
    app.on_dialog(move |_| DialogAnswer::Press(label.to_owned()));
}

/// What the dialog that shows says, where the test answers them itself.
fn dialog(app: &mut Headless) -> Result<String, String> {
    for _ in 0..100 {
        if let Some(asked) = app.pending_dialog() {
            return Ok(format!("{asked:?}"));
        }
        app.run_for(Duration::from_millis(50))?;
    }
    Err("no dialog shows".to_owned())
}

fn signed_in() -> Arc<MemoryStorage> {
    MemoryStorage::new([("session".to_owned(), SESSION.to_owned())])
}

/// Opens the chat with Lan, whose history shows.
fn open_lan(app: &mut Headless) -> Result<(), String> {
    app.wait_for("Lan")?;
    app.press("Lan")?;
    app.wait_for("Khỏe không?")
}

/// Waits for what does not show, such as a request. The app's own wait looks again
/// only when something is drawn, so it misses what happens after that.
fn until(app: &mut Headless, what: &str, done: impl Fn() -> bool) -> Result<(), String> {
    let end = std::time::Instant::now() + SOON;
    loop {
        match app.wait_until(what, Duration::from_millis(50), |_| done()) {
            Err(problem) if std::time::Instant::now() > end => return Err(problem),
            Err(_) => {}
            Ok(()) => return Ok(()),
        }
    }
}

fn write(app: &mut Headless, body: &str) -> Result<(), String> {
    app.type_text("text:Nhắn tin", body)?;
    app.press("role:button[Gửi]")
}

#[test]
fn a_message_written_offline_is_sent_after_a_restart() -> Result<(), String> {
    let storage = signed_in();
    let mut app = launch(storage.clone(), &[LIST, FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/send_message", 503, "{}")]);
    open_lan(&mut app)?;
    write(&mut app, "Mai gặp")?;
    app.wait_for("Chờ kết nối, sẽ tự gửi lại.")?;
    drop(app);
    let unsent: serde_json::Value = serde_json::from_str(&storage.entries()["chat:unsent"]).unwrap();
    assert_eq!(unsent[0]["body"], "Mai gặp");

    // Sent under the id it had, or a lost answer would send it twice.
    let stored = format!(
        r#"{{"id":{},"seq":9,"conversation_id":"c1","sender_id":"me","body":"Mai gặp","created_at":"2026-12-28T10:05:00+00:00"}}"#,
        unsent[0]["id"],
    );
    let mut app = launch(storage.clone(), &[LIST, FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/send_message", 200, &stored)]);
    open_lan(&mut app)?;
    app.wait_for("Mai gặp")?;
    until(&mut app, "the message is stored", || !storage.entries().contains_key("chat:unsent"))?;
    assert!(!app.shows("Chờ kết nối, sẽ tự gửi lại.") && !app.shows("Đang gửi…"));
    Ok(())
}

#[test]
fn what_was_read_shows_without_a_server_until_signing_out() -> Result<(), String> {
    let storage = signed_in();
    let mut app = launch(storage.clone(), &[LIST, FRIENDS, READ, HISTORY]);
    open_lan(&mut app)?;
    drop(app);

    let mut app = launch(storage.clone(), &[]);
    app.wait_for("Nhóm Hè")?;
    open_lan(&mut app)?;
    app.back()?;
    choose(&mut app, "Đăng xuất");
    open_tab(&mut app, ACCOUNT)?;
    app.press("role:button[Đăng xuất]")?;
    app.wait_for("role:button[Đăng nhập]")?;
    assert!(storage.entries().is_empty(), "{:?}", storage.entries().keys());
    Ok(())
}

#[test]
fn a_reply_shows_what_it_answers() -> Result<(), String> {
    let stored = r#"{"id":"m2","seq":2,"conversation_id":"c1","sender_id":"me","body":"Mình khỏe","created_at":"2026-12-28T10:01:00+00:00","reply_to":"m1"}"#;
    let mut app = start(true, &[LIST, FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/send_message", 200, stored)]);
    open_lan(&mut app)?;
    app.long_press("Khỏe không?")?;
    app.press("role:button[Trả lời]")?;
    app.wait_for("text:Trả lời Lan: Khỏe không?")?;
    write(&mut app, "Mình khỏe")?;
    app.wait_for("text:Lan: Khỏe không?")?;
    app.wait_for_gone("text:Trả lời Lan: Khỏe không?", SOON)
}

#[test]
fn a_message_is_copied() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, READ, HISTORY]);
    open_lan(&mut app)?;
    app.long_press("Khỏe không?")?;
    app.press("role:button[Sao chép]")?;
    assert_eq!(app.screen().clipboard(), Some("Khỏe không?"));
    Ok(())
}

#[test]
fn a_refused_message_can_be_discarded() -> Result<(), String> {
    let storage = signed_in();
    let mut app = launch(storage.clone(), &[LIST, FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/send_message", 403, "{}")]);
    open_lan(&mut app)?;
    write(&mut app, "Alo")?;
    app.wait_for("Chưa gửi được. Chạm để gửi lại.")?;
    app.long_press("Alo")?;
    app.press("role:button[Xóa tin chưa gửi]")?;
    app.wait_for_gone("Alo", SOON)?;
    assert!(!storage.entries().contains_key("chat:unsent"));
    Ok(())
}

const ME: (&str, u16, &str) = ("GET /rest/v1/profiles*", 200, r#"[{"id":"me","username":"toi","display_name":"Tôi"}]"#);
const EMAIL: (&str, u16, &str) = ("GET /auth/v1/user", 200, r#"{"id":"me","email":"a@b.vn"}"#);
const LOGOUT: (&str, u16, &str) = ("POST /auth/v1/logout?scope=local", 204, "");
const CONFIRMED: (&str, u16, &str) = (
    "POST /auth/v1/token?grant_type=password",
    200,
    r#"{"access_token":"t2","refresh_token":"r2","expires_in":3600,"user":{"id":"me"}}"#,
);

fn open_security(app: &mut Headless) -> Result<(), String> {
    open_tab(app, ACCOUNT)?;
    app.press("role:button[Tài khoản]")?;
    app.type_text("text:Mật khẩu hiện tại", "matkhau123")
}

#[test]
fn deleting_the_account_needs_the_right_password() -> Result<(), String> {
    let refused = r#"{"error_code":"invalid_credentials"}"#;
    let mut app = start(true, &[LIST, FRIENDS, ME, EMAIL, ("POST /auth/v1/token?grant_type=password", 400, refused)]);
    open_security(&mut app)?;
    choose(&mut app, "Xóa tài khoản");
    app.press("role:button[Xóa tài khoản]")?;
    app.wait_for("Mật khẩu hiện tại không đúng.")
}

#[test]
fn a_deleted_account_leaves_nothing_on_the_device() -> Result<(), String> {
    let storage = signed_in();
    let mut app = launch(storage.clone(), &[
        LIST, FRIENDS, ME, EMAIL, LOGOUT, CONFIRMED,
        ("POST /rest/v1/rpc/my_files", 200, "[]"),
        ("POST /rest/v1/rpc/my_sticker_files", 200, "[]"),
        ("POST /rest/v1/rpc/delete_account", 204, ""),
    ]);
    open_security(&mut app)?;
    choose(&mut app, "Xóa tài khoản");
    app.press("role:button[Xóa tài khoản]")?;
    app.wait_for("role:button[Đăng nhập]")?;
    assert!(storage.entries().is_empty());
    Ok(())
}

#[test]
fn the_password_is_changed() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, ME, EMAIL, LOGOUT, CONFIRMED, ("PUT /auth/v1/user", 200, "{}")]);
    open_security(&mut app)?;
    app.type_text("text:Mật khẩu mới", "matkhaumoi1")?;
    app.press("role:button[Đổi mật khẩu]")?;
    app.wait_for("Đã lưu mật khẩu mới.")
}

#[test]
fn a_reaction_is_given_and_shown() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/react", 204, "")]);
    open_lan(&mut app)?;
    app.long_press("Khỏe không?")?;
    app.press("role:button[😂]")?;
    app.wait_for_gone("text:👍", SOON)?;
    app.wait_for("text:😂")?;
    // The same again takes it back.
    app.long_press("Khỏe không?")?;
    app.wait_for("text:👍")?;
    app.press("role:button[😂]")?;
    app.wait_for_gone("text:😂", SOON)
}

#[test]
fn back_closes_the_actions_of_a_message_only() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, READ, HISTORY]);
    open_lan(&mut app)?;
    app.long_press("Khỏe không?")?;
    app.wait_for("role:button[👍]")?;
    app.back()?;
    app.wait_for_gone("role:button[👍]", SOON)?;
    app.wait_for("Khỏe không?")
}

#[test]
fn a_found_message_opens_in_its_conversation() -> Result<(), String> {
    let hits = r#"[{"id":"m1","seq":1,"conversation_id":"c1","sender_id":"u2","sender_name":"Lan","body":"Khỏe không?","created_at":"2026-12-28T10:00:00+00:00"}]"#;
    let mut app = start(true, &[LIST, FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/search_messages", 200, hits)]);
    app.wait_for("Chào bạn")?;
    app.type_text("text:Tìm kiếm", "khoe")?;
    app.wait_for("Khỏe không?")?;
    app.press("Khỏe không?")?;
    app.wait_for("text:Nhắn tin")?;
    app.wait_for("role:button[Gửi]")?;
    // Back to the results.
    app.back()?;
    app.wait_for_gone("role:button[Gửi]", SOON)?;
    app.wait_for("Khỏe không?")?;
    // Back once more, to the list.
    app.back()?;
    app.wait_for("Chào bạn")?;
    assert!(!app.shows("Khỏe không?"));
    Ok(())
}

#[test]
fn a_conversation_is_found_by_its_name() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, READ, IN_GROUP, HISTORY, ("POST /rest/v1/rpc/search_messages", 200, "[]")]);
    app.wait_for("Chào bạn")?;
    app.type_text("text:Tìm kiếm", "nhom he")?;
    app.wait_for("Không tìm thấy tin nhắn nào.")?;
    app.wait_for("Cuộc trò chuyện")?;
    assert!(app.shows("Nhóm Hè") && !app.shows("Chào bạn"));
    app.press("role:button[Xóa tìm kiếm]")?;
    app.wait_for("Chào bạn")?;
    app.type_text("text:Tìm kiếm", "nhom")?;
    app.wait_for_gone("Chào bạn", SOON)?;
    app.press("Nhóm Hè")?;
    app.wait_for("role:button[Chi tiết]")
}

#[test]
fn a_conversation_is_muted() -> Result<(), String> {
    let muted = CONVERSATIONS.replacen("\"unread\":3", "\"unread\":3,\"muted\":true,\"muted_until\":\"2099-01-01T00:00:00+00:00\"", 1);
    let mut app = start(true, &[("POST /rest/v1/rpc/list_conversations", 200, &muted), FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/mute_for", 400, r#"{"code":"CW005"}"#)]);
    app.wait_for("Đã tắt thông báo")?;
    open_lan(&mut app)?;
    app.press("role:button[Chi tiết]")?;
    app.wait_for("text:Thiết lập tin nhắn")?;
    app.wait_for(&format!("text:{}", crate::quiet::label(Some("2099-01-01T00:00:00+00:00"))))?;
    app.press("role:switch[Thông báo tin nhắn]")?;
    app.wait_for("Không tìm thấy, hoặc bạn không còn quyền.")
}

#[test]
fn a_conversation_is_muted_for_a_while() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/mute_for", 400, r#"{"code":"CW005"}"#)]);
    open_lan(&mut app)?;
    app.press("role:button[Chi tiết]")?;
    app.wait_for("text:Thiết lập tin nhắn")?;
    // Asked first: nothing is sent without an answer.
    choose(&mut app, "Hủy");
    app.press("role:switch[Thông báo tin nhắn]")?;
    app.wait_for_gone("Không tìm thấy, hoặc bạn không còn quyền.", SOON)?;
    choose(&mut app, "30 phút");
    app.press("role:switch[Thông báo tin nhắn]")?;
    app.wait_for("Không tìm thấy, hoặc bạn không còn quyền.")
}

#[test]
fn a_friend_who_is_here_is_shown_as_online() -> Result<(), String> {
    let seen = r#"[{"user_id":"u2","seconds":5}]"#;
    let mut app = start(true, &[LIST, FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/check_in", 200, seen)]);
    open_lan(&mut app)?;
    app.wait_for("text:Đang hoạt động")
}

const RECOVER: (&str, u16, &str) = ("POST /auth/v1/recover", 200, "{}");

fn ask_for_a_code(app: &mut Headless) -> Result<(), String> {
    app.press("role:button[Quên mật khẩu]")?;
    app.type_text("text:Email hoặc số điện thoại", "a@b.vn")?;
    app.press("role:button[Gửi mã]")?;
    app.type_text("text:Mã đã nhận", "12345678")?;
    app.type_text("text:Mật khẩu mới", "matkhaumoi1")?;
    app.press("role:button[Đổi mật khẩu]")
}

#[test]
fn a_forgotten_password_is_replaced_by_a_code() -> Result<(), String> {
    let session = r#"{"access_token":"t","refresh_token":"r","expires_in":3600,"user":{"id":"me"}}"#;
    let mut app = start(false, &[RECOVER, ("POST /auth/v1/verify", 200, session), ("PUT /auth/v1/user", 200, "{}"), LIST, FRIENDS]);
    ask_for_a_code(&mut app)?;
    app.wait_for("Chào bạn")
}

#[test]
fn a_wrong_code_is_explained() -> Result<(), String> {
    let mut app = start(false, &[RECOVER, ("POST /auth/v1/verify", 403, r#"{"error_code":"otp_expired"}"#)]);
    ask_for_a_code(&mut app)?;
    app.wait_for("Mã không đúng hoặc đã hết hạn.")
}

const WITH_FILES: &str = r#"[
{"id":"10000000-0000-4000-8000-000000000003","seq":3,"conversation_id":"c1","sender_id":"u2","body":"","created_at":"2026-12-28T10:02:00+00:00","attachment":{"kind":"voice","path":"c1/10000000-0000-4000-8000-000000000003","name":"v.m4a","size":9,"mime":"audio/mp4","duration":65.4}},
{"id":"10000000-0000-4000-8000-000000000002","seq":2,"conversation_id":"c1","sender_id":"u2","body":"","created_at":"2026-12-28T10:01:00+00:00","attachment":{"kind":"file","path":"c1/10000000-0000-4000-8000-000000000002","name":"cv.pdf","size":2048,"mime":"application/pdf"}},
{"id":"m1","seq":1,"conversation_id":"c1","sender_id":"u2","body":"Khỏe không?","created_at":"2026-12-28T10:00:00+00:00"}]"#;

#[test]
fn files_of_others_show_and_signing_out_removes_them() -> Result<(), String> {
    let folder = Folder::new();
    let history = ("GET /rest/v1/messages*", 200, WITH_FILES);
    let mut app = launch_with(signed_in(), &[
        LIST, FRIENDS, READ, LOGOUT, history,
        ("GET /storage/v1/object/authenticated/chat-media/*", 200, "sound"),
    ], Some(&folder));
    open_lan(&mut app)?;
    app.wait_for("text:cv.pdf")?;
    app.wait_for("text:2 KB · Chạm để tải")?;
    app.wait_for("text:Tin thoại 1:05")?;
    assert_eq!(folder.files(), 1);
    app.back()?;
    choose(&mut app, "Đăng xuất");
    open_tab(&mut app, ACCOUNT)?;
    app.press("role:button[Đăng xuất]")?;
    app.wait_for("role:button[Đăng nhập]")?;
    assert_eq!(folder.files(), 0);
    Ok(())
}

fn pick(app: &mut Headless, what: &'static str) -> Result<(), String> {
    app.press("role:button[Gửi ảnh, video hoặc file]")?;
    app.press(&format!("role:button[{what}]"))
}

#[test]
fn a_file_waits_for_the_network_across_a_restart() -> Result<(), String> {
    let (folder, storage) = (Folder::new(), signed_in());
    let mut app = launch_with(storage.clone(), &[
        LIST, FRIENDS, READ, HISTORY, ("POST /storage/v1/object/chat-media/*", 503, "{}"),
    ], Some(&folder));
    open_lan(&mut app)?;
    pick(&mut app, "File")?;
    app.wait_for("text:cv.pdf")?;
    app.wait_for("Chờ kết nối, sẽ tự gửi lại.")?;
    drop(app);
    assert_eq!(folder.files(), 1);

    let unsent: serde_json::Value = serde_json::from_str(&storage.entries()["chat:unsent"]).unwrap();
    let stored = serde_json::json!({
        "id": unsent[0]["id"], "seq": 9, "conversation_id": "c1", "sender_id": "me", "body": "",
        "created_at": "2026-12-28T10:05:00+00:00", "attachment": unsent[0]["attachment"],
    }).to_string();
    // An upload whose answer was lost is there already.
    let mut app = launch_with(storage.clone(), &[
        LIST, FRIENDS, READ, HISTORY,
        ("POST /storage/v1/object/chat-media/*", 400, r#"{"statusCode":"409","error":"Duplicate","message":"exists"}"#),
        ("POST /rest/v1/rpc/send_message", 200, &stored),
    ], Some(&folder));
    open_lan(&mut app)?;
    until(&mut app, "the file is sent", || !storage.entries().contains_key("chat:unsent"))?;
    app.wait_for("text:cv.pdf")?;
    // A sent file is the server's to keep.
    assert_eq!(folder.files(), 0);
    app.back()?;
    app.wait_for("text:Bạn: 📎 cv.pdf")
}

#[test]
fn a_picture_is_refused_and_given_up() -> Result<(), String> {
    let folder = Folder::new();
    let mut app = launch_with(signed_in(), &[
        LIST, FRIENDS, READ, HISTORY, ("POST /storage/v1/object/chat-media/*", 403, r#"{"error":"Unauthorized"}"#),
    ], Some(&folder));
    open_lan(&mut app)?;
    pick(&mut app, "Ảnh a01.jpg")?;
    app.press("role:button[Gửi 1]")?;
    app.wait_for("Chưa gửi được. Chạm để gửi lại.")?;
    app.long_press("Chưa gửi được. Chạm để gửi lại.")?;
    app.press("role:button[Xóa tin chưa gửi]")?;
    app.wait_for_gone("Chưa gửi được. Chạm để gửi lại.", SOON)?;
    assert_eq!(folder.files(), 0);
    Ok(())
}

#[test]
fn the_user_chooses_a_picture_of_themselves() -> Result<(), String> {
    let mut app = start(true, &[
        LIST, FRIENDS, ME,
        ("POST /storage/v1/object/avatars/*", 200, "{}"),
        ("PATCH /rest/v1/profiles*", 204, ""),
    ]);
    open_tab(&mut app, ACCOUNT)?;
    app.press("role:button[Sửa hồ sơ]")?;
    app.press("role:button[Chọn ảnh đại diện]")?;
    app.wait_for("role:button[Đổi ảnh đại diện]")?;
    app.press("role:button[Gỡ ảnh]")?;
    app.wait_for("role:button[Chọn ảnh đại diện]")
}

const RINGING: &str = r#"[{"id":"k1","conversation_id":"c1","caller_id":"u2","caller_name":"Lan","video":true}]"#;
const NO_CALL: (&str, u16, &str) = ("POST /rest/v1/rpc/incoming_call", 200, "[]");

#[test]
fn a_call_rings_and_is_declined() -> Result<(), String> {
    let mut app = start(true, &[
        LIST,
        FRIENDS,
        ("POST /rest/v1/rpc/incoming_call", 200, RINGING),
        ("POST /rest/v1/rpc/follow_call", 200, r#"{"state":"ringing","signals":[]}"#),
        ("POST /rest/v1/rpc/end_call", 204, ""),
    ]);
    app.wait_for("Gọi video cho bạn")?;
    app.press("text:Từ chối")?;
    app.wait_for_gone("Gọi video cho bạn", SOON)
}

#[test]
fn an_answered_call_connects() -> Result<(), String> {
    let mut app = start(true, &[
        LIST,
        FRIENDS,
        ("POST /rest/v1/rpc/incoming_call", 200, RINGING),
        ("POST /rest/v1/rpc/follow_call", 200, r#"{"state":"ringing","signals":[]}"#),
        ("POST /rest/v1/rpc/answer_call", 204, ""),
    ]);
    app.wait_for("Gọi video cho bạn")?;
    app.press("text:Nghe")?;
    app.wait_for("Đang kết nối…")?;
    app.wait_for("text:Đổi camera")?;
    app.press("text:Loa ngoài")?;
    app.wait_for("Đang kết nối…")
}

/// The camera takes as long to open as the server to answer.
#[test]
fn an_answered_call_opens_the_camera_before_the_server_answers() -> Result<(), String> {
    for (status, body, then) in [
        (204, "", "Đang kết nối…"),
        (400, r#"{"code":"CW005","message":"no such call"}"#, "Cuộc gọi đã kết thúc."),
    ] {
        let mut slow = answer(status, body);
        slow.delay = Duration::from_millis(1500);
        let routes = [
            LIST,
            FRIENDS,
            ("POST /rest/v1/rpc/incoming_call", 200, RINGING),
            ("POST /rest/v1/rpc/follow_call", 200, r#"{"state":"ringing","signals":[]}"#),
        ];
        let routes = routes.iter().map(|(route, status, body)| on_server(route, answer(*status, body)));
        let network =
            Arc::new(StubNetwork::new(routes.chain([on_server("POST /rest/v1/rpc/answer_call", slow)])));
        let mut app = launch_against(Os::Android, signed_in(), network, None);
        let pages = |app: &Headless| app.screen().layout_nodes().iter().filter(|node| node.kind == nsh_core::ViewKind::WebView).count();
        app.wait_for("Gọi video cho bạn")?;
        assert_eq!(pages(&app), 0, "no camera while it rings");
        app.press("text:Nghe")?;
        app.wait(Duration::from_millis(300))?;
        assert!(app.screen().count("text:Gọi video cho bạn")? == 1, "the server did not answer yet");
        assert_eq!(pages(&app), 1);
        app.wait_for(then)?;
        assert_eq!(pages(&app), usize::from(status == 204), "the camera goes with a call that is over");
    }
    Ok(())
}

#[test]
fn a_call_answered_on_another_device_stops_ringing() -> Result<(), String> {
    let mut app = start(true, &[
        LIST,
        FRIENDS,
        ("POST /rest/v1/rpc/incoming_call", 200, RINGING),
        ("POST /rest/v1/rpc/follow_call", 200, r#"{"state":"accepted","signals":[]}"#),
    ]);
    app.wait_for("Đã nghe trên máy khác.")?;
    app.wait_for_gone("Đã nghe trên máy khác.", SOON)
}

#[test]
fn a_call_to_somebody_busy_says_so_and_goes() -> Result<(), String> {
    let busy = r#"{"code":"CW008","message":"busy"}"#;
    let mut app = start(true, &[LIST, FRIENDS, READ, HISTORY, NO_CALL, ("POST /rest/v1/rpc/start_call", 400, busy)]);
    open_lan(&mut app)?;
    app.press("Gọi thoại")?;
    app.wait_for("Người này đang có cuộc gọi khác.")?;
    app.wait_for_gone("Người này đang có cuộc gọi khác.", SOON)
}

#[test]
fn an_unanswered_call_ends() -> Result<(), String> {
    let mut app = start(true, &[
        LIST,
        FRIENDS,
        READ,
        HISTORY,
        NO_CALL,
        ("POST /rest/v1/rpc/start_call", 204, ""),
        ("POST /rest/v1/rpc/follow_call", 200, r#"{"state":"ended","signals":[]}"#),
        ("POST /rest/v1/rpc/end_call", 204, ""),
    ]);
    open_lan(&mut app)?;
    app.press("Gọi thoại")?;
    app.wait_for("Không trả lời.")?;
    app.wait_for_gone("Không trả lời.", SOON)
}

/// Or it would go on ringing there: the server may hear of the end before it
/// has the call.
#[test]
fn a_call_given_up_at_once_ends_after_it_was_made() -> Result<(), String> {
    let mut slow = answer(204, "");
    slow.delay = Duration::from_millis(1500);
    let routes = [LIST, FRIENDS, READ, HISTORY, NO_CALL, ("POST /rest/v1/rpc/end_call", 204, "")];
    let routes = routes.iter().map(|(route, status, body)| on_server(route, answer(*status, body)));
    let network =
        Arc::new(StubNetwork::new(routes.chain([on_server("POST /rest/v1/rpc/start_call", slow)])));
    let mut app = launch_against(Os::Android, signed_in(), network.clone(), None);
    open_lan(&mut app)?;
    app.press("Gọi thoại")?;
    app.wait_for("Đang gọi…")?;
    app.press("text:Kết thúc")?;
    app.wait_for_gone("Đang gọi…", SOON)?;
    // Nothing on the screen changes any more.
    app.wait(Duration::from_millis(2500))?;
    let ends = network.requests().iter().filter(|request| request.url.ends_with("/end_call")).count();
    assert_eq!(ends, 2, "at once, and when the call is there");
    Ok(())
}

/// The caller is told whether a device of the other person has the call.
#[test]
fn a_call_says_whether_it_rings_there() -> Result<(), String> {
    for (state, status) in [
        (r#"{"state":"ringing","rings":false,"signals":[]}"#, "Đang gọi…"),
        (r#"{"state":"ringing","rings":true,"signals":[]}"#, "Đang đổ chuông…"),
    ] {
        let mut app = start(true, &[
            LIST,
            FRIENDS,
            READ,
            HISTORY,
            NO_CALL,
            ("POST /rest/v1/rpc/start_call", 204, ""),
            ("POST /rest/v1/rpc/follow_call", 200, state),
            ("POST /rest/v1/rpc/end_call", 204, ""),
        ]);
        open_lan(&mut app)?;
        app.press("Gọi thoại")?;
        app.wait_for(status)?;
        app.press("text:Kết thúc")?;
        app.wait_for_gone(status, SOON)?;
    }
    Ok(())
}

const GROUP_RINGS: &str = r#"[{"id":"k2","conversation_id":"g1","title":"Nhóm Hè","starter_name":"Lan","video":true,"ringing":true}]"#;
const GROUP_GOES_ON: &str = r#"[{"id":"k2","conversation_id":"g1","title":"Nhóm Hè","starter_name":"Lan","video":false,"ringing":false}]"#;
const NOBODY: &str = r#"{"state":"on","people":[],"signals":[]}"#;
const WITH_LAN: &str = r#"{"state":"on","people":[{"seat":4,"name":"Lan"}],"signals":[]}"#;

#[test]
fn a_group_call_rings_and_is_declined() -> Result<(), String> {
    let mut app = start(true, &[
        LIST,
        FRIENDS,
        NO_CALL,
        ("POST /rest/v1/rpc/my_group_calls", 200, GROUP_RINGS),
        ("POST /rest/v1/rpc/decline_group_call", 204, ""),
    ]);
    app.wait_for("Lan gọi video nhóm")?;
    app.press("text:Từ chối")?;
    app.wait_for_gone("Lan gọi video nhóm", SOON)
}

#[test]
fn a_group_call_is_answered() -> Result<(), String> {
    let mut app = start(true, &[
        LIST,
        FRIENDS,
        NO_CALL,
        ("POST /rest/v1/rpc/my_group_calls", 200, GROUP_RINGS),
        ("POST /rest/v1/rpc/join_group_call", 200, "5"),
        ("POST /rest/v1/rpc/follow_group_call", 200, WITH_LAN),
        ("POST /rest/v1/rpc/leave_group_call", 204, ""),
    ]);
    app.wait_for("Lan gọi video nhóm")?;
    app.press("text:Nghe")?;
    app.wait_for("Đang kết nối…")?;
    app.wait_for("text:Đổi camera")?;
    app.press("text:Kết thúc")?;
    app.wait_for_gone("Đang kết nối…", SOON)
}

#[test]
fn a_group_is_called() -> Result<(), String> {
    let mut app = start(true, &[
        LIST,
        FRIENDS,
        READ,
        IN_GROUP,
        ("GET /rest/v1/messages*", 200, "[]"),
        NO_CALL,
        ("POST /rest/v1/rpc/my_group_calls", 200, "[]"),
        ("POST /rest/v1/rpc/start_group_call", 200, "4"),
        ("POST /rest/v1/rpc/follow_group_call", 200, NOBODY),
        ("POST /rest/v1/rpc/leave_group_call", 204, ""),
    ]);
    app.wait_for("Nhóm Hè")?;
    app.press("Nhóm Hè")?;
    app.press("Gọi thoại nhóm")?;
    app.wait_for("Đang gọi…")?;
    app.press("text:Kết thúc")?;
    app.wait_for_gone("Đang gọi…", SOON)
}

#[test]
fn a_group_call_going_on_is_joined_from_its_room() -> Result<(), String> {
    let mut app = start(true, &[
        LIST,
        FRIENDS,
        READ,
        IN_GROUP,
        ("GET /rest/v1/messages*", 200, "[]"),
        NO_CALL,
        ("POST /rest/v1/rpc/my_group_calls", 200, GROUP_GOES_ON),
        ("POST /rest/v1/rpc/join_group_call", 400, r#"{"code":"CW012","message":"full"}"#),
    ]);
    app.wait_for("Nhóm Hè")?;
    app.press("Nhóm Hè")?;
    app.wait_for("Đang có cuộc gọi nhóm")?;
    app.press("role:button[Tham gia]")?;
    app.wait_for("Cuộc gọi đã đủ người.")?;
    app.wait_for_gone("Cuộc gọi đã đủ người.", SOON)
}

#[test]
fn a_group_call_that_ended_says_so() -> Result<(), String> {
    let mut app = start(true, &[
        LIST,
        FRIENDS,
        NO_CALL,
        ("POST /rest/v1/rpc/my_group_calls", 200, GROUP_RINGS),
        ("POST /rest/v1/rpc/join_group_call", 200, "5"),
        ("POST /rest/v1/rpc/follow_group_call", 200, r#"{"state":"ended","people":[],"signals":[]}"#),
    ]);
    app.wait_for("Lan gọi video nhóm")?;
    app.press("text:Nghe")?;
    app.wait_for("Cuộc gọi đã kết thúc.")?;
    app.wait_for_gone("Cuộc gọi đã kết thúc.", SOON)
}

#[test]
fn the_tabs_switch_and_back_returns_to_the_conversations() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, READ, HISTORY, ME]);
    app.wait_for("Chào bạn")?;
    open_tab(&mut app, FRIENDS_TAB)?;
    app.wait_for("Minh")?;
    assert!(!app.shows("Chào bạn") && !app.shows("role:button[Tạo nhóm]"));
    open_tab(&mut app, ACCOUNT)?;
    app.wait_for("role:button[Đăng xuất]")?;
    assert!(!app.shows("Minh"));
    // From a page over the tab, back returns to the tab.
    app.press("role:button[Tài khoản]")?;
    app.wait_for("text:Mật khẩu hiện tại")?;
    app.back()?;
    app.wait_for("role:button[Đăng xuất]")?;
    open_tab(&mut app, CHATS)?;
    app.wait_for("Chào bạn")?;
    assert!(!app.shows("role:button[Đăng xuất]"));
    Ok(())
}

#[test]
fn a_tab_without_its_name_says_it_to_screen_readers() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, READ, HISTORY, ME]);
    app.wait_for("Chào bạn")?;
    app.wait_for("role:tab[Bạn bè, 1]")?;
    // Only the one that shows is written out.
    assert!(app.shows("Trò chuyện") && !app.shows("Bạn bè"));
    open_tab(&mut app, FRIENDS_TAB)?;
    app.wait_for("text:Bạn bè")?;
    app.wait_for("role:tab[Trò chuyện, 3]")?;
    assert!(!app.shows("Trò chuyện"));
    app.press("role:tab[Trò chuyện, 3]")?;
    // The row that stands out for what is new in it opens as any other.
    open_lan(&mut app)
}

#[test]
fn the_desktop_has_the_same_tabs() -> Result<(), String> {
    let mut app = launch_on(Os::Windows, signed_in(), &[LIST, FRIENDS, READ, HISTORY, ME], None);
    app.wait_for("Chào bạn")?;
    app.wait_for("role:tab[Bạn bè, 1]")?;
    app.press("role:tab[Bạn bè, 1]")?;
    app.wait_for("Minh")?;
    app.press("role:tab[Tài khoản]")?;
    app.wait_for("role:button[Đăng xuất]")?;
    app.press("role:tab[Trò chuyện, 3]")?;
    open_lan(&mut app)
}

const DEVICES: &str = r#"[
{"id":"s1","name":"Google Pixel 9","created_at":"2026-12-20T10:00:00+00:00","last_at":"2026-12-28T10:00:00+00:00","current":true},
{"id":"s2","name":"Samsung S24","created_at":"2026-12-21T10:00:00+00:00","last_at":"2026-12-27T10:00:00+00:00","current":false},
{"id":"s3","name":null,"created_at":"2026-12-22T10:00:00+00:00","last_at":"2026-12-26T10:00:00+00:00","current":false}]"#;

#[test]
fn the_devices_signed_in_are_listed_and_signed_out() -> Result<(), String> {
    let mut app = start(true, &[
        LIST, FRIENDS, ME, EMAIL,
        ("POST /rest/v1/rpc/list_sessions", 200, DEVICES),
        ("POST /rest/v1/rpc/end_sessions", 204, ""),
    ]);
    open_tab(&mut app, ACCOUNT)?;
    app.press("role:button[Thiết bị đăng nhập]")?;
    app.wait_for("text:Google Pixel 9")?;
    app.wait_for("text:Đang dùng")?;
    app.wait_for("text:Samsung S24")?;
    app.wait_for("text:Thiết bị không rõ")?;
    // Not for this device.
    assert_eq!(app.screen().count("role:button[Đăng xuất]")?, 2);
    choose(&mut app, "Đăng xuất");
    app.press("role:button[Đăng xuất mọi thiết bị khác]")?;
    app.wait_for("text:Đã đăng xuất. Nếu app đang mở ở đó, nó sẽ thoát trong khoảng một phút.")
}

#[test]
fn a_device_signed_out_from_another_leaves_nothing() -> Result<(), String> {
    let storage = signed_in();
    let gone = ("GET /auth/v1/user", 403, r#"{"error_code":"session_not_found"}"#);
    let mut app = launch(storage.clone(), &[LIST, FRIENDS, gone]);
    app.wait_for("role:button[Đăng nhập]")?;
    assert!(storage.entries().is_empty());
    Ok(())
}

#[test]
fn the_appearance_is_kept_across_a_restart() -> Result<(), String> {
    let storage = signed_in();
    let mut app = launch(storage.clone(), &[LIST, FRIENDS, ME, EMAIL]);
    open_tab(&mut app, ACCOUNT)?;
    app.press("role:button[Giao diện]")?;
    app.press("role:radio[Tối]")?;
    app.wait_for("role:radio[Tối] >> Đang chọn")?;
    assert_eq!(storage.entries()["appearance"], "dark");
    drop(app);

    let mut app = launch(storage, &[LIST, FRIENDS, ME, EMAIL]);
    open_tab(&mut app, ACCOUNT)?;
    app.wait_for("text:Tối")
}

const SHOWN: (&str, u16, &str) = ("POST /rest/v1/rpc/activity_shown", 200, "true");

#[test]
fn the_activity_status_is_hidden() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, ME, SHOWN, ("POST /rest/v1/rpc/set_activity_shown", 204, "")]);
    open_tab(&mut app, ACCOUNT)?;
    app.press("role:button[Quyền riêng tư]")?;
    app.wait_for("role:switch[Trạng thái hoạt động]")?;
    app.wait_for("Bạn bè thấy khi bạn đang hoạt động và lần cuối bạn mở app. Tắt đi thì bạn cũng không thấy của họ.")?;
    app.press("role:switch[Trạng thái hoạt động]")?;
    app.wait_for("Bạn bè không thấy khi nào bạn hoạt động, và bạn cũng không thấy của họ.")
}

#[test]
fn a_blocked_person_is_unblocked_from_the_account() -> Result<(), String> {
    let people = r#"[{"id":"u4","username":"tam","display_name":"Tâm","state":"blocked"}]"#;
    let mut app = start(true, &[LIST, ("POST /rest/v1/rpc/list_people", 200, people), ME, SHOWN, ("POST /rest/v1/rpc/set_blocked", 204, "")]);
    open_tab(&mut app, ACCOUNT)?;
    app.press("role:button[Quyền riêng tư]")?;
    app.wait_for("text:Tâm")?;
    app.press("role:button[Bỏ chặn]")
}

#[test]
fn a_new_name_shows_on_the_account() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, ME, EMAIL, ("PATCH /rest/v1/profiles*", 204, "")]);
    open_tab(&mut app, ACCOUNT)?;
    app.wait_for("text:Tôi")?;
    app.wait_for("text:@toi")?;
    app.press("role:button[Sửa hồ sơ]")?;
    app.press("role:button[Lưu]")?;
    app.wait_for("Đã lưu.")?;
    app.back()?;
    app.press("role:button[Tài khoản]")?;
    app.wait_for("text:a@b.vn")
}

const HOA: (&str, u16, &str) = (
    "POST /rest/v1/rpc/find_by_phone",
    200,
    r#"[{"phone":"+84912345678","id":"u9","username":"hoa","display_name":"Hoa Trần","avatar_path":null}]"#,
);

#[test]
fn a_friend_is_found_by_phone_number() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, HOA, ("GET /rest/v1/profiles*", 200, "[]")]);
    open_tab(&mut app, FRIENDS_TAB)?;
    app.type_text("text:Tên người dùng hoặc số điện thoại", "0912 345 678")?;
    app.wait_for("text:số chưa xác minh · @hoa")
}

#[test]
fn friends_are_found_in_the_address_book() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, HOA, ("POST /rest/v1/rpc/add_friend", 204, "")]);
    open_tab(&mut app, FRIENDS_TAB)?;
    app.press("role:button[Tìm bạn từ danh bạ]")?;
    app.press("role:button[Tìm trong danh bạ]")?;
    app.wait_for("text:Hoa Trần")?;
    app.wait_for("text:danh bạ: Chị Hoa · @hoa")?;
    app.press("role:button[Kết bạn]")
}

#[test]
fn a_wrong_phone_number_is_not_saved() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, ME, ("POST /rest/v1/rpc/my_phone", 200, "null")]);
    open_tab(&mut app, ACCOUNT)?;
    app.wait_for("text:Tôi")?;
    app.press("role:button[Sửa hồ sơ]")?;
    app.type_text("text:Số điện thoại", "12")?;
    app.press("role:button[Lưu]")?;
    app.wait_for("text:Số điện thoại không đúng. Ví dụ: 0912 345 678.")
}

// --- Changing, forwarding, polls, saved messages, marks, timers, drafts -----

const REFUSED: &str = r#"{"code":"CW009"}"#;
const NOT_ALLOWED: &str = "Trưởng nhóm chưa cho thành viên làm việc này.";

/// A time as the server writes it, this many seconds from now.
fn in_seconds(seconds: i64) -> String {
    (chrono::Utc::now() + chrono::Duration::seconds(seconds)).to_rfc3339()
}

/// A message of Lan's conversation, with `more` said of it.
fn message(id: &str, seq: i64, sender: &str, body: &str, at: &str, more: &str) -> String {
    let body = serde_json::to_string(body).unwrap();
    format!(
        r#"{{"id":"{id}","seq":{seq},"conversation_id":"c1","sender_id":"{sender}","body":{body},"created_at":"{at}"{more}}}"#
    )
}

fn history(messages: &[String]) -> String {
    format!("[{}]", messages.join(","))
}

#[test]
fn an_own_message_is_changed_and_the_draft_comes_back() -> Result<(), String> {
    let lan = message("m1", 1, "u2", "Khỏe không?", &in_seconds(-120), "");
    let sent = in_seconds(-60);
    let mine = message("m2", 2, "me", "Mình kho", &sent, "");
    let old = message("m0", 0, "me", "Xưa rồi", &in_seconds(-60 * 60 * 49), "");
    let rows = history(&[mine, lan, old]);
    let mut app = start(true, &[LIST, FRIENDS, READ, ("GET /rest/v1/messages*", 200, &rows), ("POST /rest/v1/rpc/edit_message", 204, "")]);
    open_lan(&mut app)?;
    // Neither others' nor old ones.
    for other in ["Khỏe không?", "Xưa rồi"] {
        app.long_press(other)?;
        app.wait_for("role:button[Trả lời]")?;
        assert!(!app.shows("role:button[Sửa]"), "{other}");
        app.back()?;
    }
    app.type_text("text:Nhắn tin", "dở dang")?;
    app.long_press("Mình kho")?;
    app.press("role:button[Sửa]")?;
    app.wait_for("Đang sửa tin nhắn")?;
    app.type_text("text:Mình kho", "ẻ")?;
    app.press("role:button[Gửi]")?;
    app.wait_for("Mình khoẻ")?;
    app.wait_for_gone("Đang sửa tin nhắn", SOON)?;
    app.wait_for("dở dang")?;
    app.wait_for(&format!("text:{} · Đã sửa", crate::ui::hour(&sent)))
}

#[test]
fn a_change_that_is_refused_stays_in_the_field() -> Result<(), String> {
    let rows = history(&[message("m2", 2, "me", "Khỏe không?", &in_seconds(-60), "")]);
    let mut app = start(true, &[LIST, FRIENDS, READ, ("GET /rest/v1/messages*", 200, &rows), ("POST /rest/v1/rpc/edit_message", 400, r#"{"code":"CW013"}"#)]);
    open_lan(&mut app)?;
    app.long_press("Khỏe không?")?;
    app.press("role:button[Sửa]")?;
    app.press("role:button[Gửi]")?;
    app.wait_for("Chỉ sửa được tin trong 48 giờ sau khi gửi.")?;
    assert!(app.shows("Đang sửa tin nhắn"));
    app.press("role:button[Bỏ]")?;
    app.wait_for_gone("Đang sửa tin nhắn", SOON)
}

#[test]
fn a_message_is_sent_on_to_a_group() -> Result<(), String> {
    let copy = message("x", 9, "me", "Khỏe không?", &in_seconds(0), r#","forwarded":true"#).replace("\"c1\"", "\"g1\"");
    let mut app = start(true, &[LIST, FRIENDS, READ, IN_GROUP, HISTORY, ("POST /rest/v1/rpc/send_message", 200, &copy)]);
    open_lan(&mut app)?;
    app.long_press("Khỏe không?")?;
    app.press("role:button[Chuyển tiếp]")?;
    app.wait_for("Chọn nơi gửi đến")?;
    app.press("role:button[Nhóm Hè]")?;
    app.press("role:button[Gửi đến 1 nơi]")?;
    app.wait_for_gone("Gửi đến 1 nơi", SOON)?;
    app.back()?;
    app.wait_for("text:Bạn: Khỏe không?")
}

#[test]
fn a_file_sent_on_is_copied_on_the_server() -> Result<(), String> {
    let file = |path: &str| format!(r#","attachment":{{"kind":"file","path":"{path}","name":"cv.pdf","size":2048,"mime":"application/pdf"}}"#);
    let rows = history(&[message("m1", 1, "u2", "Khỏe không?", &in_seconds(-90), ""), message("m2", 2, "u2", "", &in_seconds(-60), &file("c1/m2"))]);
    let refused = [LIST, FRIENDS, READ, IN_GROUP, ("GET /rest/v1/messages*", 200, &*rows), ("POST /storage/v1/object/copy", 403, "{}"), ("POST /rest/v1/rpc/send_message", 503, "{}")];
    let mut app = start(true, &refused);
    open_lan(&mut app)?;
    app.long_press("cv.pdf")?;
    app.press("role:button[Chuyển tiếp]")?;
    app.press("role:button[Lan]")?;
    app.press("role:button[Gửi đến 1 nơi]")?;
    // Refused by the copy; the message itself would be tried again.
    app.wait_for("Chưa gửi được. Chạm để gửi lại.")?;
    app.wait_for("Đã chuyển tiếp")
}

#[test]
fn what_another_app_shares_is_sent_on() -> Result<(), String> {
    let folder = Folder::new();
    // One of the system's copies, and one that is too large.
    let copies = folder.0.join("nsh-shared-files");
    std::fs::create_dir_all(&copies).unwrap();
    let (fits, large) = (copies.join("thư.txt"), copies.join("phim.bin"));
    std::fs::write(&fits, "nội dung").unwrap();
    std::fs::File::create(&large).unwrap().set_len(26 * 1024 * 1024).unwrap();
    let routes = [LIST, FRIENDS, READ, HISTORY, ("POST /storage/v1/object/media/*", 503, "{}")];
    let mut app = launch_with(signed_in(), &routes, Some(&folder));
    app.wait_for("Lan")?;
    for file in [&fits, &large] {
        app.open_with_url(&format!("file:///{}", file.to_string_lossy().replace('\\', "/").trim_start_matches('/')))?;
    }
    app.wait_for("text:thư.txt")?;
    app.wait_for("1 file không gửi được: rỗng, hoặc lớn hơn 25 MB.")?;
    assert!(!large.exists());
    app.press("role:button[Lan]")?;
    app.press("role:button[Gửi đến 1 nơi]")?;
    // Its room, with the file on its way.
    app.wait_for("Khỏe không?")?;
    app.wait_for("text:thư.txt")?;
    assert!(!fits.exists(), "the message has its own");
    Ok(())
}

#[test]
fn a_shared_video_is_looked_into_and_played() -> Result<(), String> {
    let folder = Folder::new();
    let clip = folder.0.join("phim.mp4");
    // As a phone's camera begins one.
    std::fs::write(&clip, b"\0\0\0\x18ftypmp42\0\0\0\0isommp42").unwrap();
    let routes = [LIST, FRIENDS, READ, HISTORY, ("POST /storage/v1/object/chat-media/*", 503, "{}")];
    let mut app = launch_with(signed_in(), &routes, Some(&folder));
    app.wait_for("Lan")?;
    app.open_with_url(&format!("file:///{}", clip.to_string_lossy().replace('\\', "/").trim_start_matches('/')))?;
    app.wait_for("text:phim.mp4")?;
    app.press("role:button[Lan]")?;
    app.press("role:button[Gửi đến 1 nơi]")?;
    // Its length, instead of its name.
    app.wait_for("text:0:12")?;
    assert!(clip.exists(), "not a copy of the system's");
    app.press("text:0:12")?;
    app.wait_for("text:Video")?;
    app.back()
}

#[test]
fn a_large_video_is_fetched_when_it_is_played() -> Result<(), String> {
    let folder = Folder::new();
    let video = r#","attachment":{"kind":"file","path":"c1/00000000-0000-4000-8000-000000000001","name":"a.mp4","size":10485760,"mime":"video/mp4","width":640,"height":360,"duration":65}"#;
    let rows = history(&[message("00000000-0000-4000-8000-000000000001", 1, "u2", "", &in_seconds(-90), video)]);
    let routes = [LIST, FRIENDS, READ, ("GET /rest/v1/messages*", 200, &*rows), ("GET /storage/v1/object/authenticated/*", 404, "{}")];
    let mut app = launch_with(signed_in(), &routes, Some(&folder));
    app.wait_for("Lan")?;
    app.press("Lan")?;
    app.wait_for("text:1:05 · 10,0 MB")?;
    app.press("text:1:05 · 10,0 MB")?;
    app.wait_for("Không tải được video.")
}

#[test]
fn pictures_sent_together_are_one_album() -> Result<(), String> {
    let folder = Folder::new();
    let picture = |n: i64, more: &str| {
        let id = format!("00000000-0000-4000-8000-00000000000{n}");
        let more = format!(
            r#","album":"00000000-0000-4000-8000-0000000000aa","attachment":{{"kind":"image","path":"c1/{id}","name":"a.jpg","size":10,"mime":"image/jpeg","width":4,"height":3}}{more}"#
        );
        message(&id, n, "u2", "", "2026-12-28T10:00:00+00:00", &more)
    };
    let rows = history(&[picture(3, ""), picture(2, r#","reactions":{"me":"❤️"}"#), picture(1, "")]);
    let routes = [
        LIST, FRIENDS, READ, ("GET /rest/v1/messages*", 200, &*rows),
        ("GET /storage/v1/object/authenticated/*", 404, "{}"),
    ];
    let mut app = launch_with(signed_in(), &routes, Some(&folder));
    app.wait_for("Lan")?;
    app.press("Lan")?;
    app.wait_for("text:Tải lại >> nth=2")?;
    // One time for all, and the reaction on its own picture.
    assert_eq!(app.screen().count("text:Tải lại")?, 3);
    let hour = crate::ui::hour("2026-12-28T10:00:00+00:00");
    assert_eq!(app.screen().count(&format!("text:{hour}"))?, 1);
    assert_eq!(app.screen().count("text:❤️")?, 1);
    // What is done with a picture is done with that one alone.
    app.long_press("text:❤️")?;
    app.wait_for("role:button[Trả lời]")
}

fn with_saved() -> String {
    let saved = r#",{"id":"s1","is_group":false,"title":"Tin nhắn đã lưu","is_owner":false,"member_count":1,"peer_id":null,"peer_read_seq":null,"last_body":"mua sữa","last_deleted":false,"last_sender_id":"me","last_sender_name":"Tôi","last_at":"2026-12-28T08:00:00+00:00","unread":0,"is_saved":true}]"#;
    format!("{}{saved}", CONVERSATIONS.strip_suffix(']').unwrap())
}

#[test]
fn saved_messages_open_from_the_account_and_take_a_message() -> Result<(), String> {
    let copy = message("x", 9, "me", "Khỏe không?", &in_seconds(0), r#","forwarded":true"#).replace("\"c1\"", "\"s1\"");
    let list = with_saved();
    let mut app = start(true, &[("POST /rest/v1/rpc/list_conversations", 200, &list), FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/send_message", 200, &copy)]);
    app.wait_for("text:mua sữa")?;
    open_lan(&mut app)?;
    app.long_press("Khỏe không?")?;
    app.press("role:button[Lưu lại]")?;
    app.wait_for("Đã lưu vào Tin nhắn đã lưu.")?;
    app.back()?;
    app.wait_for_gone("text:mua sữa", SOON)?;
    open_tab(&mut app, ACCOUNT)?;
    app.press("role:button[Tin nhắn đã lưu]")?;
    app.wait_for("text:Nhắn tin")?;
    assert!(!app.shows("role:button[Gọi thoại]"));
    Ok(())
}

#[test]
fn a_poll_is_voted_on_and_ended() -> Result<(), String> {
    let poll = message("m1", 1, "me", "Khỏe không?\nCó\nKhông", &in_seconds(-60), r#","poll":{"multiple":false,"options":2,"closed":false},"votes":{"u2":[1]}"#);
    let rows = history(&[poll]);
    let mut app = start(true, &[LIST, FRIENDS, READ, ("GET /rest/v1/messages*", 200, &rows), ("POST /rest/v1/rpc/vote", 204, ""), ("POST /rest/v1/rpc/close_poll", 204, "")]);
    open_lan(&mut app)?;
    app.wait_for("text:1 người đã chọn")?;
    // Held, an option is not chosen.
    app.long_press("role:button[Có, 0 người chọn]")?;
    app.wait_for("role:button[Chuyển tiếp]")?;
    app.back()?;
    app.wait_for_gone("role:button[Chuyển tiếp]", SOON)?;
    app.press("role:button[Có, 0 người chọn]")?;
    app.wait_for("role:button[Có, 1 người chọn, bạn đã chọn]")?;
    app.wait_for("text:2 người đã chọn")?;
    // Another option in its place, then none.
    app.press("role:button[Không, 1 người chọn]")?;
    app.wait_for("role:button[Không, 2 người chọn, bạn đã chọn]")?;
    app.press("role:button[Không, 2 người chọn, bạn đã chọn]")?;
    app.wait_for("text:1 người đã chọn")?;
    app.long_press("Khỏe không?")?;
    app.press("role:button[Kết thúc bình chọn]")?;
    app.wait_for("text:Đã kết thúc · 1 người đã chọn")
}

#[test]
fn a_poll_is_asked_in_a_group() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, READ, IN_GROUP, HISTORY, ("POST /rest/v1/rpc/send_message", 503, "{}")]);
    open_group(&mut app)?;
    app.press("role:button[Gửi ảnh, video hoặc file]")?;
    app.press("role:button[Bình chọn]")?;
    app.type_text("text:Câu hỏi", "Ăn gì?")?;
    app.type_text("text:Lựa chọn 1", "Phở")?;
    app.press("role:button[Thêm lựa chọn]")?;
    app.type_text("text:Lựa chọn 3", "Bún")?;
    app.press("role:button[Gửi bình chọn]")?;
    app.wait_for("Ăn gì?")?;
    app.wait_for("Phở")?;
    app.wait_for("Bún")?;
    app.wait_for("Chưa ai chọn")
}

#[test]
fn messages_delete_themselves_and_the_timer_is_set() -> Result<(), String> {
    let sent = in_seconds(-30);
    let rows = history(&[
        message("m1", 1, "u2", "Khỏe không?", &in_seconds(-60), ""),
        message("m2", 2, "u2", "Mật khẩu là 1234", &sent, &format!(r#","expires_at":"{}""#, in_seconds(3))),
    ]);
    let storage = signed_in();
    let mut app = launch(storage.clone(), &[LIST, FRIENDS, READ, ("GET /rest/v1/messages*", 200, &rows), ("POST /rest/v1/rpc/set_timer", 400, REFUSED)]);
    open_lan(&mut app)?;
    app.wait_for("Mật khẩu là 1234")?;
    app.wait_for(&format!("text:{} · Tự xóa", crate::ui::hour(&sent)))?;
    app.wait_for_gone("Mật khẩu là 1234", Duration::from_secs(10))?;
    assert!(app.shows("Khỏe không?"));
    assert!(!storage.entries()["chat:thread:c1"].contains("1234"));
    app.press("role:button[Chi tiết]")?;
    choose(&mut app, "1 ngày");
    app.press("role:button[Tin nhắn tự xóa: Tắt]")?;
    app.wait_for(NOT_ALLOWED)
}

#[test]
fn a_conversation_has_its_theme() -> Result<(), String> {
    let list = CONVERSATIONS.replace(r#""title":"Lan""#, r#""theme":"ocean","title":"Lan""#);
    let mut app = start(true, &[("POST /rest/v1/rpc/list_conversations", 200, &list), FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/set_theme", 400, REFUSED)]);
    open_lan(&mut app)?;
    app.press("role:button[Chi tiết]")?;
    app.press("role:button[Chủ đề: Đại dương]")?;
    app.wait_for("Dùng luôn nhé 😍")?;
    // Nothing changes until it is confirmed.
    app.press("role:radio[Hoa hồng]")?;
    let _ = app.wait_until("nothing is sent", Duration::from_secs(1), |_| false);
    assert!(!app.shows(NOT_ALLOWED));
    app.press("role:button[Áp dụng]")?;
    app.wait_for(NOT_ALLOWED)?;
    app.back()?;
    app.wait_for("role:button[Chủ đề: Đại dương]")
}

#[test]
fn a_confirmed_theme_closes_its_page() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/set_theme", NO_CONTENT.0, NO_CONTENT.1)]);
    open_lan(&mut app)?;
    app.press("role:button[Chi tiết]")?;
    app.press("role:button[Chủ đề: Mặc định]")?;
    app.press("role:radio[Hoa hồng]")?;
    app.press("role:button[Áp dụng]")?;
    app.wait_for("role:button[Chủ đề: Mặc định]")?;
    assert!(!app.shows("Dùng luôn nhé 😍"));
    Ok(())
}

#[test]
fn the_background_is_blurred_from_the_theme() -> Result<(), String> {
    // The server would refuse a theme: the blur is not its business.
    let storage = signed_in();
    let mut app = launch(storage.clone(), &[LIST, FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/set_theme", 400, REFUSED)]);
    open_lan(&mut app)?;
    app.press("role:button[Chi tiết]")?;
    app.press("role:button[Chủ đề: Mặc định]")?;
    // There is nothing to blur yet.
    assert!(!app.shows("Độ mờ hình nền"));
    app.press("role:button[Chọn hình nền để làm mờ]")?;
    app.press("role:radio[Hình vẽ]")?;
    app.press("role:button[Áp dụng]")?;
    app.wait_for("text:0%")?;
    // Past the end of it.
    app.drag("role:adjustable", point(px(900.0), px(0.0)), DragOptions::default())?;
    app.wait_for("text:100%")?;
    // Nothing is saved until it is confirmed.
    assert!(!storage.entries()["chat:wallpapers"].contains('+'));
    app.press("role:button[Áp dụng]")?;
    app.wait_for("role:button[Hình nền: Hình vẽ · Mờ 100%]")?;
    assert!(storage.entries()["chat:wallpapers"].contains("doodles+100"));
    Ok(())
}

#[test]
fn a_wallpaper_is_kept_until_signing_out() -> Result<(), String> {
    let (folder, storage) = (Folder::new(), signed_in());
    let pictures = || std::fs::read_dir(folder.0.join("wallpapers")).map_or(0, Iterator::count);
    let routes = [LIST, FRIENDS, READ, HISTORY, LOGOUT];
    let mut app = launch_with(storage.clone(), &routes, Some(&folder));
    open_lan(&mut app)?;
    app.press("role:button[Chi tiết]")?;
    app.press("role:button[Hình nền: Không có]")?;
    app.press("role:button[Chọn ảnh từ máy]")?;
    app.wait_for("Đang chọn")?;
    // Left without confirming it: nothing changes, and the picture goes.
    app.back()?;
    app.press("role:button[Hình nền: Không có]")?;
    assert_eq!(pictures(), 0);
    app.press("role:button[Chọn ảnh từ máy]")?;
    app.wait_for("Đang chọn")?;
    app.press("role:button[Áp dụng cho mọi cuộc trò chuyện]")?;
    app.wait_for("role:button[Hình nền: Ảnh của bạn]")?;
    assert_eq!(pictures(), 1);
    drop(app);

    let mut app = launch_with(storage.clone(), &routes, Some(&folder));
    open_group(&mut app)?;
    app.press("role:button[Chi tiết]")?;
    app.press("role:button[Hình nền: Ảnh của bạn]")?;
    app.press("role:radio[Bạc hà]")?;
    app.press("role:button[Áp dụng]")?;
    app.wait_for("role:button[Hình nền: Bạc hà]")?;
    // The picture stays when it is blurred.
    app.back()?;
    app.back()?;
    open_lan(&mut app)?;
    app.press("role:button[Chi tiết]")?;
    app.press("role:button[Hình nền: Ảnh của bạn]")?;
    app.drag("role:adjustable", point(px(900.0), px(0.0)), DragOptions::default())?;
    app.press("role:button[Áp dụng]")?;
    app.wait_for("role:button[Hình nền: Ảnh của bạn · Mờ 100%]")?;
    // Still behind the others.
    assert_eq!(pictures(), 1);
    app.back()?;
    app.back()?;
    choose(&mut app, "Đăng xuất");
    open_tab(&mut app, ACCOUNT)?;
    app.press("role:button[Đăng xuất]")?;
    app.wait_for("Quên mật khẩu")?;
    assert_eq!(pictures(), 0);
    assert!(!storage.entries().contains_key("chat:wallpapers"));
    Ok(())
}

#[test]
fn conversations_are_filtered_kept_on_top_and_put_away() -> Result<(), String> {
    let list = CONVERSATIONS.replace(r#""title":"Nhóm Hè""#, r#""archived":true,"title":"Nhóm Hè""#).replace(r#""title":"Lan""#, r#""pinned":true,"title":"Lan""#);
    let mut app = start(true, &[("POST /rest/v1/rpc/list_conversations", 200, &list), FRIENDS, ("POST /rest/v1/rpc/mark_conversation", 400, REFUSED)]);
    app.wait_for("Chào bạn")?;
    app.wait_for("Đã ghim")?;
    assert!(!app.shows("Nhóm Hè"));
    app.press("role:button[Lưu trữ]")?;
    app.wait_for("Nhóm Hè")?;
    assert!(!app.shows("Chào bạn"));
    app.press("role:button[Nhóm]")?;
    app.wait_for("Không có cuộc trò chuyện nào ở đây.")?;
    app.press("role:button[Chưa đọc]")?;
    app.wait_for("Chào bạn")?;
    choose(&mut app, "Bỏ ghim");
    app.long_press("Chào bạn")?;
    app.wait_for(NOT_ALLOWED)
}

#[test]
fn a_draft_is_kept_across_a_restart() -> Result<(), String> {
    let storage = signed_in();
    let routes = [LIST, FRIENDS, READ, HISTORY];
    let mut app = launch(storage.clone(), &routes);
    open_lan(&mut app)?;
    app.type_text("text:Nhắn tin", "Mai mình")?;
    app.back()?;
    app.wait_for("text:Bản nháp: Mai mình")?;
    // Nothing on screen says when it is saved.
    let _ = app.wait_until("the draft is saved", Duration::from_secs(1), |_| false);
    assert!(storage.entries()["chat:drafts"].contains("Mai mình"));
    drop(app);
    let mut app = launch(storage, &routes);
    app.wait_for("Lan")?;
    app.press("Lan")?;
    app.wait_for("Mai mình")
}

// --- Naming people, messages for later, nicknames, links, large emoji -------

const NO_CONTENT: (u16, &str) = (204, "");

#[test]
fn a_person_is_named_in_a_group() -> Result<(), String> {
    let storage = signed_in();
    let mut app = launch(storage.clone(), &[LIST, FRIENDS, READ, IN_GROUP, HISTORY, ("POST /rest/v1/rpc/send_message", 503, "{}")]);
    open_group(&mut app)?;
    app.type_text("text:Nhắn tin", "chào @l")?;
    app.press("role:button[Nhắc Lan]")?;
    app.wait_for("chào @Lan ")?;
    app.wait_for_gone("role:button[Nhắc Lan]", SOON)?;
    app.press("role:button[Gửi]")?;
    app.wait_for("Chờ kết nối, sẽ tự gửi lại.")?;
    let unsent: serde_json::Value = serde_json::from_str(&storage.entries()["chat:unsent"]).unwrap();
    assert_eq!(unsent[0]["mentions"], serde_json::json!(["u2"]));
    Ok(())
}

#[test]
fn being_named_shows_in_the_list() -> Result<(), String> {
    let list = CONVERSATIONS.replace(r#""title":"Nhóm Hè""#, r#""mentioned":true,"title":"Nhóm Hè""#);
    let mut app = start(true, &[("POST /rest/v1/rpc/list_conversations", 200, &list), FRIENDS]);
    app.wait_for("Có người nhắc đến bạn")?;
    assert_eq!(app.screen().count("text:@")?, 1);
    Ok(())
}

const WAITING: &str = r#"[{"id":"w1","body":"Chúc mừng sinh nhật","send_at":"2099-01-01T01:00:00+00:00","failed":false},{"id":"w2","body":"Hỏng rồi","send_at":"2026-01-01T01:00:00+00:00","failed":true}]"#;

#[test]
fn messages_for_later_are_listed_and_cancelled() -> Result<(), String> {
    let mut app = start(true, &[
        LIST, FRIENDS, READ, HISTORY,
        ("POST /rest/v1/rpc/my_scheduled", 200, WAITING),
        ("POST /rest/v1/rpc/cancel_scheduled", NO_CONTENT.0, NO_CONTENT.1),
    ]);
    open_lan(&mut app)?;
    app.press("text:2 tin hẹn giờ")?;
    app.wait_for("text:Đang chờ (2)")?;
    app.wait_for("Chúc mừng sinh nhật")?;
    app.wait_for("Không gửi được. Có thể bạn không còn quyền nhắn ở đây.")?;
    app.press("role:button[Hủy] >> nth=0")?;
    app.wait_for("text:Đang chờ (1)")?;
    app.wait_for_gone("Chúc mừng sinh nhật", SOON)
}

#[test]
fn a_draft_becomes_a_message_for_later() -> Result<(), String> {
    let mut app = start(true, &[
        LIST, FRIENDS, READ, HISTORY,
        ("POST /rest/v1/rpc/my_scheduled", 200, WAITING),
        ("POST /rest/v1/rpc/schedule_message", NO_CONTENT.0, NO_CONTENT.1),
    ]);
    open_lan(&mut app)?;
    app.type_text("text:Nhắn tin", "Mai nhé")?;
    app.press("role:button[Gửi ảnh, video hoặc file]")?;
    app.press("role:button[Hẹn giờ gửi]")?;
    app.wait_for("Mai nhé")?;
    app.press("role:button[Sáng mai 8:00]")?;
    app.press("role:button[Thêm giờ]")?;
    app.press("role:button[Gửi lúc 09:00, ngày mai]")?;
    app.wait_for("text:Nội dung tin nhắn")?;
    app.back()?;
    // Not left in the field to be sent twice.
    app.wait_for("text:Nhắn tin")
}

#[test]
fn too_many_messages_for_later_are_refused() -> Result<(), String> {
    let refused = r#"{"code":"CW014"}"#;
    let mut app = start(true, &[LIST, FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/my_scheduled", 200, "[]"), ("POST /rest/v1/rpc/schedule_message", 400, refused)]);
    open_lan(&mut app)?;
    app.type_text("text:Nhắn tin", "Mai nhé")?;
    app.press("role:button[Gửi ảnh, video hoặc file]")?;
    app.press("role:button[Hẹn giờ gửi]")?;
    app.press("role:button[Sáng mai 8:00]")?;
    app.press("role:button[Gửi lúc 08:00, ngày mai]")?;
    app.wait_for("Bạn có quá nhiều tin đang hẹn giờ. Hủy bớt rồi thử lại.")?;
    // Still there to be sent now.
    app.wait_for("Mai nhé")
}

#[test]
fn a_message_is_to_be_reminded_of() -> Result<(), String> {
    let list = with_saved();
    let mut app = start(true, &[("POST /rest/v1/rpc/list_conversations", 200, &list), FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/my_scheduled", 200, "[]")]);
    open_lan(&mut app)?;
    app.long_press("Khỏe không?")?;
    app.press("role:button[Nhắc tôi]")?;
    app.wait_for("text:Nhắc hẹn")?;
    app.wait_for("⏰ Lan: Khỏe không?")?;
    app.press("role:button[Sáng mai 8:00]")?;
    app.wait_for("role:button[Nhắc lúc 08:00, ngày mai]")
}

const CALLED: (&str, u16, &str) = ("GET /rest/v1/nicknames*", 200, r#"[{"other_id":"u2","name":"Bé Lan"}]"#);

#[test]
fn a_nickname_is_given_and_shown() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/set_nickname", NO_CONTENT.0, NO_CONTENT.1)]);
    open_lan(&mut app)?;
    app.press("role:button[Chi tiết]")?;
    assert!(!app.shows("Lưu biệt danh"));
    app.type_text("text:Biệt danh", "Bé Lan")?;
    app.press("role:button[Lưu biệt danh]")?;
    app.wait_for_gone("Lưu biệt danh", SOON)?;
    // The button went before the work was over: the next press must work too.
    app.type_text("text:Bé Lan", " ơi")?;
    app.press("role:button[Lưu biệt danh]")?;
    app.wait_for_gone("Lưu biệt danh", SOON)?;
    app.clear("text:Bé Lan ơi")?;
    app.type_text("text:Biệt danh", "Bé Lan")?;
    app.press("role:button[Lưu biệt danh]")?;
    app.wait_for_gone("Lưu biệt danh", SOON)?;
    app.back()?;
    app.back()?;
    open_tab(&mut app, FRIENDS_TAB)?;
    app.wait_for("text:Bé Lan")?;
    app.wait_for("text:@lan · Lan")
}

#[test]
fn members_go_by_their_nicknames() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, READ, IN_GROUP, HISTORY, CALLED]);
    open_group(&mut app)?;
    app.wait_for("text:Bé Lan")?;
    app.press("role:button[Chi tiết]")?;
    app.press("role:button[Thành viên (2)]")?;
    app.wait_for("text:Bé Lan")
}

#[test]
fn a_link_shows_what_it_leads_to() -> Result<(), String> {
    let rows = history(&[
        message("m1", 1, "u2", "Khỏe không?", &in_seconds(-90), ""),
        message("m2", 2, "u2", "xem https://a.vn/x nhé", &in_seconds(-60), ""),
    ]);
    let page = r#"{"title":"Bài hay","description":"Đọc đi","host":"a.vn"}"#;
    let mut app = start(true, &[LIST, FRIENDS, READ, ("GET /rest/v1/messages*", 200, &rows), ("POST /functions/v1/link-preview", 200, page)]);
    open_lan(&mut app)?;
    app.wait_for("text:Bài hay")?;
    app.wait_for("text:a.vn")?;
    // Held, it is a message as any other.
    app.long_press("text:Bài hay")?;
    app.wait_for("role:button[Chuyển tiếp]")
}

#[test]
fn an_emoji_is_sent_with_one_press() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/send_message", 503, "{}")]);
    open_lan(&mut app)?;
    app.press("role:button[Biểu cảm]")?;
    app.press("role:button[Emoji]")?;
    app.press("text:🎉")?;
    app.wait_for("Chờ kết nối, sẽ tự gửi lại.")?;
    assert_eq!(app.screen().count("text:🎉")?, 2);
    // Back closes the emoji, then the conversation.
    app.back()?;
    app.wait_until("one is left", SOON, |app| app.count("text:🎉").is_ok_and(|count| count == 1))
}
