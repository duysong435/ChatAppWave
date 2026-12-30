//! What was done in a group.

use super::*;

#[test]
fn the_changes_of_a_group_are_listed() -> Result<(), String> {
    let rows = r#"[{"id":"m9","seq":9,"conversation_id":"g1","sender_id":"u2","body":"đã đổi tên nhóm thành Hè","is_event":true,"created_at":"2026-12-28T10:00:00+00:00"}]"#;
    let mut app = start(true, &[
        LIST, FRIENDS, READ, IN_GROUP, ("GET /rest/v1/messages*is_event=is.true*", 200, rows), HISTORY,
    ]);
    open_group(&mut app)?;
    app.press("role:button[Chi tiết]")?;
    app.press("text:Nhật ký nhóm")?;
    app.wait_for("text:Lan đã đổi tên nhóm thành Hè")
}

#[test]
fn a_log_that_did_not_load_is_tried_again() -> Result<(), String> {
    let mut app = start(true, &[
        LIST, FRIENDS, READ, IN_GROUP, ("GET /rest/v1/messages*is_event=is.true*", 503, "{}"), HISTORY,
    ]);
    open_group(&mut app)?;
    app.press("role:button[Chi tiết]")?;
    app.press("text:Nhật ký nhóm")?;
    app.wait_for("text:Thử lại")
}
