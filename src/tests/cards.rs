//! Places and people sent as cards.

use super::{strangers::{against, sent}, *};

const TAKEN: (&str, u16, &str) = ("POST /rest/v1/rpc/send_message", 200, r#"{"id":"x","seq":2,"conversation_id":"c1","sender_id":"me","body":"ok","created_at":"2026-12-28T10:01:00+00:00"}"#);

#[test]
fn a_place_is_sent_after_the_user_saw_it() -> Result<(), String> {
    let (mut app, network) = against(&[LIST, FRIENDS, READ, HISTORY, TAKEN]);
    open_lan(&mut app)?;
    app.press("role:button[Gửi ảnh, video hoặc file]")?;
    app.press("role:button[Vị trí]")?;
    app.wait_for("text:Đã tìm thấy vị trí của bạn")?;
    assert!(sent(&network, "send_message").is_empty(), "nothing is sent before they say so");
    app.press("role:button[Gửi vị trí này]")?;
    app.settle();
    let body = sent(&network, "send_message")[0]["p_body"].clone();
    assert_eq!(body, "📍 Vị trí\nhttps://www.google.com/maps/search/?api=1&query=10.77691,106.70099");
    Ok(())
}

#[test]
fn a_place_shows_as_a_card_that_opens_the_map() -> Result<(), String> {
    let place = r#"[{"id":"m1","seq":1,"conversation_id":"c1","sender_id":"u2","body":"📍 Vị trí\nhttps://www.google.com/maps/search/?api=1&query=10.77691,106.70099","created_at":"2026-12-28T10:00:00+00:00"}]"#;
    let mut app = start(true, &[LIST, FRIENDS, READ, ("GET /rest/v1/messages*", 200, place)]);
    app.wait_for("text:Lan")?;
    app.press("text:Lan")?;
    app.wait_for("text:Mở bản đồ")?;
    app.press("text:Mở bản đồ")?;
    app.settle();
    let opened = app.screen().opened_urls().to_vec();
    assert_eq!(opened, ["https://www.google.com/maps/search/?api=1&query=10.77691,106.70099"]);
    Ok(())
}

#[test]
fn a_friends_card_is_sent() -> Result<(), String> {
    let (mut app, network) = against(&[LIST, FRIENDS, READ, HISTORY, TAKEN]);
    open_lan(&mut app)?;
    app.press("role:button[Gửi ảnh, video hoặc file]")?;
    app.press("role:button[Danh thiếp]")?;
    app.wait_for("text:Bạn bè")?;
    app.press("role:button[Lan]")?;
    app.settle();
    let body = sent(&network, "send_message")[0]["p_body"].clone();
    assert_eq!(body, "👤 Lan\nhttps://test.supabase.co/functions/v1/join?u=lan");
    Ok(())
}

#[test]
fn a_card_leads_to_the_person() -> Result<(), String> {
    let card = r#"[{"id":"m1","seq":1,"conversation_id":"c1","sender_id":"u2","body":"👤 Hoa Trần\nhttps://test.supabase.co/functions/v1/join?u=hoa","created_at":"2026-12-28T10:00:00+00:00"}]"#;
    let hoa = r#"[{"id":"u9","username":"hoa","display_name":"Hoa Trần"}]"#;
    let mut app = start(true, &[LIST, FRIENDS, READ, ("GET /rest/v1/messages*", 200, card), ("GET /rest/v1/profiles*", 200, hoa)]);
    app.wait_for("text:Lan")?;
    app.press("text:Lan")?;
    app.wait_for("text:@hoa")?;
    app.press("text:Hoa Trần")?;
    app.wait_for("role:button[Kết bạn]")
}
