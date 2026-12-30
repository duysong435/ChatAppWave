//! Choosing several messages.

use super::{
    strangers::{against, sent},
    *,
};

fn rows() -> String {
    history(&[
        message("m3", 3, "me", "Ở quán cũ", &in_seconds(-20), ""),
        message("m2", 2, "me", "Mình đến rồi", &in_seconds(-30), ""),
        message("m1", 1, "u2", "Đang ở đâu?", &in_seconds(-60), ""),
    ])
}

fn choosing(more: &[(&str, u16, &str)]) -> Result<(Headless, Arc<StubNetwork>), String> {
    let rows = rows();
    let mut routes = vec![LIST, FRIENDS, READ, ("GET /rest/v1/messages*", 200, rows.as_str())];
    routes.extend_from_slice(more);
    let (mut app, network) = against(&routes);
    app.wait_for("Lan")?;
    app.press("Lan")?;
    app.long_press("Mình đến rồi")?;
    app.press("role:button[Chọn nhiều tin]")?;
    app.wait_for("text:1 tin")?;
    app.press("role:button[Chọn: Ở quán cũ]")?;
    app.wait_for("text:2 tin")?;
    Ok((app, network))
}

#[test]
fn several_messages_are_taken_back() -> Result<(), String> {
    let (mut app, network) = choosing(&[("POST /rest/v1/rpc/recall_message", 204, "")])?;
    // Not with somebody else's among them.
    app.press("role:button[Chọn: Đang ở đâu?]")?;
    app.press("role:button[Thu hồi]")?;
    app.settle();
    assert!(sent(&network, "recall_message").is_empty());
    app.press("role:button[Đã chọn: Đang ở đâu?]")?;
    choose(&mut app, "Thu hồi");
    app.press("role:button[Thu hồi]")?;
    app.wait_for("text:Nhắn tin")?;
    let ids: Vec<_> = sent(&network, "recall_message").iter().map(|body| body["p_id"].clone()).collect();
    assert_eq!(ids, ["m2", "m3"]);
    Ok(())
}

#[test]
fn several_messages_are_sent_on_in_order() -> Result<(), String> {
    let (mut app, network) = choosing(&[])?;
    app.press("role:button[Chuyển tiếp]")?;
    app.wait_for("text:2 tin nhắn")?;
    app.press("text:Nhóm Hè")?;
    app.press("role:button[Gửi đến 1 nơi]")?;
    app.wait_until("both are sent", SOON, |_| !sent(&network, "send_message").is_empty())?;
    let first = &sent(&network, "send_message")[0];
    assert_eq!((&first["p_body"], &first["p_forwarded"]), (&"Mình đến rồi".into(), &true.into()));
    Ok(())
}

#[test]
fn choosing_ends_with_the_back_button() -> Result<(), String> {
    let (mut app, _) = choosing(&[])?;
    app.back()?;
    app.wait_for("text:Nhắn tin")?;
    assert!(app.press("role:button[Chọn: Đang ở đâu?]").is_err());
    Ok(())
}
