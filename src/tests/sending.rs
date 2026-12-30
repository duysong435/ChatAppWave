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
