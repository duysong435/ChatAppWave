//! Polls that end by themselves, hide who chose what, or have a right answer.

use super::{
    strangers::{against, sent},
    *,
};

/// Lan's question, with `more` in its poll and `rest` beside it.
fn asked(more: &str, rest: &str) -> String {
    let poll = format!(r#","poll":{{"multiple":false,"options":2,"closed":false{more}}}{rest}"#);
    history(&[message("m1", 1, "u2", "Thủ đô của Úc?\nSydney\nCanberra", &in_seconds(-60), &poll)])
}

fn with(rows: &str) -> Result<Headless, String> {
    let mut app = start(true, &[LIST, FRIENDS, READ, ("GET /rest/v1/messages*", 200, rows)]);
    app.wait_for("Lan")?;
    app.press("Lan")?;
    app.wait_for("Thủ đô của Úc?")?;
    Ok(app)
}

#[test]
fn a_quiz_tells_its_answer_after_the_users_own() -> Result<(), String> {
    let quiz = r#","quiz":true"#;
    let mut app = with(&asked(quiz, r#","votes":{"u3":[1]}"#))?;
    app.wait_for("text:1 người đã chọn · Đố vui")?;
    app.wait_for("role:button[Sydney]")?;
    app.long_press("Thủ đô của Úc?")?;
    app.wait_for("role:button[Chuyển tiếp]")?;
    assert!(!app.shows("Ai đã chọn"), "it would tell what others answered");
    // Answered, on this device or another one.
    let app = &mut with(&asked(quiz, r#","votes":{"u3":[1],"me":[0]},"answer":1"#))?;
    app.wait_for("text:Bạn trả lời sai · 2 người đã chọn · Đố vui")?;
    assert!(app.press("role:button[Sydney, 1 người chọn, bạn đã chọn]").is_err(), "there is one try");
    assert!(app.shows("Canberra"));
    let app = &mut with(&asked(quiz, r#","votes":{"me":[1]},"answer":1"#))?;
    app.wait_for("text:Bạn trả lời đúng · 1 người đã chọn · Đố vui")
}

#[test]
fn an_answer_the_server_refuses_is_told() -> Result<(), String> {
    let rows = asked(r#","quiz":true"#, "");
    let again = r#"{"code":"CW032","message":"answered already"}"#;
    let mut app = start(true, &[LIST, FRIENDS, READ, ("GET /rest/v1/messages*", 200, &rows), ("POST /rest/v1/rpc/vote", 400, again)]);
    app.wait_for("Lan")?;
    app.press("Lan")?;
    app.wait_for("role:button[Sydney]")?;
    app.press("role:button[Sydney]")?;
    app.wait_for("text:Bạn đã trả lời câu đố này rồi.")
}

#[test]
fn a_poll_that_hides_who_chose_shows_the_users_own_choice() -> Result<(), String> {
    let rows = asked(r#","hidden":true"#, r#","votes":{"1":[0],"2":[1],"3":[1]},"picked":[1]"#);
    let mut app = with(&rows)?;
    app.wait_for("text:3 người đã chọn · Ẩn người chọn")?;
    app.wait_for("role:button[Canberra, 2 người chọn, bạn đã chọn]")?;
    app.long_press("Thủ đô của Úc?")?;
    app.wait_for("role:button[Chuyển tiếp]")?;
    assert!(!app.shows("Ai đã chọn"));
    Ok(())
}

#[test]
fn who_chose_what_is_shown() -> Result<(), String> {
    let mut app = with(&asked("", r#","votes":{"me":[0],"u2":[0]}"#))?;
    app.long_press("Thủ đô của Úc?")?;
    app.press("role:button[Ai đã chọn]")?;
    app.wait_for("text:Sydney (2)")?;
    app.wait_for("text:Canberra (0)")?;
    assert!(app.shows("Bạn"));
    Ok(())
}

#[test]
fn a_poll_ends_at_its_time() -> Result<(), String> {
    let until = chrono::Utc::now().timestamp() + 3;
    let mut app = with(&asked(&format!(r#","until":{until}"#), ""))?;
    app.wait_for("role:button[Sydney, 0 người chọn]")?;
    app.wait_until("it is over", Duration::from_secs(10), |app| app.shows("Đã kết thúc · 0 người đã chọn"))?;
    assert!(app.press("role:button[Sydney, 0 người chọn]").is_err());
    Ok(())
}

#[test]
fn a_quiz_is_made() -> Result<(), String> {
    let (mut app, network) = against(&[LIST, FRIENDS, READ, IN_GROUP, HISTORY]);
    open_group(&mut app)?;
    app.press("role:button[Gửi ảnh, video hoặc file]")?;
    app.press("role:button[Bình chọn]")?;
    app.type_text("text:Câu hỏi", "2 + 2?")?;
    app.press("role:button[Thêm lựa chọn]")?;
    app.type_text("text:Lựa chọn 1", "3")?;
    app.type_text("text:Lựa chọn 3", "4")?;
    app.press("Đố vui: có một đáp án đúng")?;
    app.press("Ẩn người chọn")?;
    app.press("role:button[Lựa chọn 3 đúng]")?;
    choose(&mut app, "Sau 1 ngày");
    app.press("role:button[Kết thúc: Khi tôi kết thúc]")?;
    app.wait_for("role:button[Kết thúc: Sau 1 ngày]")?;
    app.press("role:button[Gửi bình chọn]")?;
    app.wait_for("2 + 2?")?;
    app.settle();
    let poll = sent(&network, "send_message").first().map(|body| body["p_poll"].clone()).ok_or("nothing was sent")?;
    assert_eq!((&poll["quiz"], &poll["hidden"], &poll["answer"]), (&true.into(), &true.into(), &1.into()));
    let left = poll["until"].as_i64().unwrap_or(0) - chrono::Utc::now().timestamp();
    assert!((86_000..=86_400).contains(&left), "{left}");
    Ok(())
}
