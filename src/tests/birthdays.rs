//! Birthdays.

use chrono::Datelike;

use super::{
    strangers::{against, sent},
    *,
};

#[test]
fn a_friends_birthday_leads_to_the_chat() -> Result<(), String> {
    let today = chrono::Local::now().date_naive();
    let born = format!(r#"[{{"user_id":"u2","month":{},"day":{}}}]"#, today.month(), today.day());
    let mut app = start(true, &[LIST, FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/birthdays", 200, &born), ("POST /rest/v1/rpc/start_direct_chat", 200, "\"c1\"")]);
    app.wait_for("Lan")?;
    open_tab(&mut app, "id:tab-friends")?;
    app.press("text:Hôm nay. Nhắn một lời chúc!")?;
    app.wait_for("text:Nhắn tin")
}

#[test]
fn the_user_sets_their_birthday() -> Result<(), String> {
    let (mut app, network) = against(&[LIST, FRIENDS, ME, ("POST /rest/v1/rpc/birthdays", 200, "[]"), ("POST /rest/v1/rpc/set_birthday", 204, "")]);
    app.wait_for("Lan")?;
    open_tab(&mut app, ACCOUNT)?;
    app.press("role:button[Sửa hồ sơ]")?;
    app.press("text:Sinh nhật")?;
    app.press("role:button[Tháng 1]")?;
    app.press("role:button[Ngày 31]")?;
    // There is none in February.
    app.press("role:button[Tháng 2]")?;
    assert!(app.press("role:button[Ngày 31]").is_err());
    assert!(app.press("role:button[Lưu]").is_err());
    app.press("role:button[Ngày 29]")?;
    app.press("role:button[Lưu]")?;
    app.wait_until("it is saved", SOON, |_| !sent(&network, "set_birthday").is_empty())?;
    assert_eq!(sent(&network, "set_birthday")[0], serde_json::json!({ "p_month": 2, "p_day": 29 }));
    Ok(())
}
