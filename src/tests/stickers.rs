use super::*;

#[test]
fn a_sticker_is_sent_with_one_press() -> Result<(), String> {
    let storage = signed_in();
    let mut app =
        launch(storage.clone(), &[LIST, FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/send_message", 503, "{}")]);
    open_lan(&mut app)?;
    app.press("role:button[Biểu cảm]")?;
    app.press("role:button[Sticker 🚀]")?;
    app.wait_for("Chờ kết nối, sẽ tự gửi lại.")?;
    let unsent: serde_json::Value = serde_json::from_str(&storage.entries()["chat:unsent"]).unwrap();
    assert_eq!((&unsent[0]["sticker"], &unsent[0]["body"]), (&"rocket".into(), &"🚀".into()));
    // It shows as its picture, not as the emoji.
    assert_eq!(app.screen().count("text:🚀")?, 0);
    Ok(())
}

#[test]
fn a_sticker_the_app_does_not_know_is_an_emoji() -> Result<(), String> {
    let rows = history(&[message("m1", 1, "u2", "🦖", "2026-12-28T10:00:00+00:00", r#","sticker":"dinosaur""#)]);
    let mut app = start(true, &[LIST, FRIENDS, READ, ("GET /rest/v1/messages*", 200, &rows)]);
    app.wait_for("Lan")?;
    app.press("Lan")?;
    app.wait_for("text:🦖")
}
