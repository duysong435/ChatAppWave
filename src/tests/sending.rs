//! Other ways to send what is written.

use super::{
    strangers::{against, sent},
    *,
};

#[test]
fn a_message_can_be_sent_without_a_notification() -> Result<(), String> {
    let (mut app, network) = against(&[LIST, FRIENDS, READ, HISTORY]);
    open_lan(&mut app)?;
    choose(&mut app, "Hủy");
    app.type_text("text:Nhắn tin", "Ngủ ngon nhé")?;
    app.long_press("role:button[Gửi]")?;
    app.settle();
    assert!(sent(&network, "send_message").is_empty(), "the menu was closed");
    choose(&mut app, "Gửi không thông báo");
    app.long_press("role:button[Gửi]")?;
    app.wait_for("text:Ngủ ngon nhé")?;
    app.type_text("text:Nhắn tin", "Dậy chưa?")?;
    app.press("role:button[Gửi]")?;
    app.wait_for("text:Dậy chưa?")?;
    let silent = |body: &serde_json::Value| (body["p_body"].clone(), body["p_silent"].clone());
    let first = sent(&network, "send_message").first().map(silent);
    assert_eq!(first, Some(("Ngủ ngon nhé".into(), true.into())));
    Ok(())
}

#[test]
fn a_message_for_later_can_repeat() -> Result<(), String> {
    let waits = r#"[{"id":"w1","body":"Đóng tiền nhà","send_at":"2099-01-01T01:00:00+00:00","failed":false,"repeats":"month"}]"#;
    let (mut app, network) = against(&[
        LIST, FRIENDS, READ, HISTORY,
        ("POST /rest/v1/rpc/my_scheduled", 200, waits),
        ("POST /rest/v1/rpc/schedule_message", 204, ""),
    ]);
    open_lan(&mut app)?;
    app.press("text:1 tin hẹn giờ")?;
    app.wait_for("Đóng tiền nhà")?;
    app.wait_for("Hằng tháng")?;
    assert!(app.press("role:button[Gửi ngay]").is_err(), "the others would be gone with it");
    app.type_text("text:Nội dung tin nhắn", "Họp tuần")?;
    app.press("role:button[Hằng tuần]")?;
    app.press("role:button[Sáng mai 8:00]")?;
    app.press("role:button[Gửi lúc 08:00, ngày mai]")?;
    app.wait_for("text:Nội dung tin nhắn")?;
    let asked = sent(&network, "schedule_message");
    assert_eq!(asked.first().map(|body| body["p_repeats"].clone()), Some("week".into()));
    Ok(())
}

#[test]
fn there_are_more_reactions_than_the_first_six() -> Result<(), String> {
    let (mut app, network) = against(&[LIST, FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/react", 204, "")]);
    open_lan(&mut app)?;
    app.long_press("Khỏe không?")?;
    app.wait_for("👍")?;
    app.press("role:button[Cảm xúc khác]")?;
    app.press("🎉")?;
    app.wait_for("text:🎉")?;
    assert_eq!(sent(&network, "react").first().map(|body| body["p_emoji"].clone()), Some("🎉".into()));
    Ok(())
}

#[test]
fn who_gave_which_reaction_is_shown() -> Result<(), String> {
    let rows = history(&[message("m1", 1, "u2", "Khỏe không?", &in_seconds(-60), r#","reactions":{"me":"🔥","u2":"👍","u3":"🔥"}"#)
        .replace("c1", "g1")]);
    let mut app = start(true, &[LIST, FRIENDS, IN_GROUP, READ, ("GET /rest/v1/messages*", 200, &rows)]);
    open_group(&mut app)?;
    // The most given first.
    app.wait_for("text:🔥 2  👍")?;
    app.long_press("Khỏe không?")?;
    app.press("role:button[Xem cảm xúc]")?;
    app.wait_for("text:Cảm xúc")?;
    assert!(app.shows("Bạn"));
    app.wait_for("text:👍")
}
