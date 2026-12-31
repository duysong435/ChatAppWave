//! The page with everybody in a group.

use super::{
    strangers::{against, sent},
    *,
};

/// Minh asked to be a friend, Lan is one, Đức is neither.
const FOUR: &str = r#"[{"is_owner":false,"profile":{"id":"u5","username":"duc99","display_name":"Đức"}},{"is_owner":false,"profile":{"id":"u3","username":"minh","display_name":"Minh"}},{"is_owner":true,"profile":{"id":"me","username":"toi","display_name":"Tôi"}},{"is_owner":false,"is_admin":true,"profile":{"id":"u2","username":"lan","display_name":"Lan"}}]"#;
const ALL: (&str, u16, &str) = ("GET /rest/v1/conversation_members*", 200, FOUR);

fn open(app: &mut Headless) -> Result<(), String> {
    open_group(app)?;
    app.press("role:button[Chi tiết]")?;
    app.press("role:button[Thành viên (4)]")?;
    app.wait_for("text:trưởng nhóm · @toi")
}

#[test]
fn everybody_shows_and_is_found_by_name() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, HISTORY, ALL]);
    open(&mut app)?;
    for name in ["Tôi", "Lan", "Đức", "Minh"] {
        app.wait_for(&format!("text:{name}"))?;
    }
    // Without the marks, as one writes in a hurry.
    app.type_text("text:Tìm thành viên", "duc")?;
    app.wait_for_gone("text:Minh", SOON)?;
    assert!(app.shows("Đức") && !app.shows("Lan"));
    app.type_text("value:duc", "xyz").or_else(|_| app.type_text("text:duc", "xyz"))?;
    app.wait_for("Không có thành viên nào tên như vậy.")
}

#[test]
fn a_member_who_is_no_friend_is_asked_there() -> Result<(), String> {
    let (mut app, network) = against(&[LIST, FRIENDS, HISTORY, ALL, ("POST /rest/v1/rpc/add_friend", 400, r#"{"code":"CW002"}"#)]);
    open(&mut app)?;
    // Not for a friend, nor for the user.
    assert_eq!(app.screen().count("role:button[Kết bạn]")?, 1);
    assert_eq!(app.screen().count("role:button[Đồng ý kết bạn]")?, 1);
    app.press("role:button[Kết bạn]")?;
    app.wait_for("Không thể kết bạn với người này.")?;
    assert_eq!(sent(&network, "add_friend").len(), 1);
    Ok(())
}

#[test]
fn others_are_added_from_there() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, HISTORY, ALL]);
    open(&mut app)?;
    app.press("role:button[Thêm người]")?;
    app.wait_for("text:Chọn bạn bè (0)")
}

#[test]
fn members_that_cannot_be_fetched_are_asked_for_again() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, HISTORY, ("GET /rest/v1/conversation_members*", 500, "{}")]);
    open_group(&mut app)?;
    app.press("role:button[Chi tiết]")?;
    // As many as the list of chats says.
    app.press("role:button[Thành viên (2)]")?;
    app.wait_for("role:button[Thử lại]")
}
