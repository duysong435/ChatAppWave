//! Going to the messages of a day.

use super::*;

#[test]
fn a_day_leads_to_its_first_message() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, READ, ("GET /rest/v1/messages*created_at=gte*", 200, r#"[{"id":"m1","seq":1}]"#), HISTORY]);
    open_lan(&mut app)?;
    app.press("role:button[Chi tiết]")?;
    app.press("text:Tìm trong cuộc trò chuyện")?;
    app.press("role:button[Tháng trước]")?;
    let last_month = chrono::Local::now().date_naive().checked_sub_months(chrono::Months::new(1)).unwrap();
    app.press(&last_month.format("role:button[Đến ngày 5/%-m/%Y]").to_string())?;
    app.wait_for("text:Nhắn tin")
}

#[test]
fn a_day_after_the_last_message_says_so() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, READ, ("GET /rest/v1/messages*created_at=gte*", 200, "[]"), HISTORY]);
    open_lan(&mut app)?;
    app.press("role:button[Chi tiết]")?;
    app.press("text:Tìm trong cuộc trò chuyện")?;
    app.press(&chrono::Local::now().format("role:button[Đến ngày %-d/%-m/%Y]").to_string())?;
    app.wait_for("Không có tin nhắn nào từ ngày này.")
}
