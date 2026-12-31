//! Messages and calls from people who are not friends.

use super::*;

const RULES: (&str, u16, &str) = ("POST /rest/v1/rpc/my_stranger_rules", 200, r#"{"messages":true,"calls":false}"#);
const SHOWN: (&str, u16, &str) = ("POST /rest/v1/rpc/activity_shown", 200, "true");
const ENTRY: &str = "role:button[Tin nhắn từ người lạ]";

/// The chats, and one with Hoa, who is no friend, in this state.
fn with_hoa(state: &str) -> String {
    let hoa = format!(
        r#",{{"id":"h1","is_group":false,"title":"Hoa Trần","is_owner":false,"member_count":2,"peer_id":"u9","peer_read_seq":0,"last_body":"Mình mua xe nhé","last_deleted":false,"last_sender_id":"u9","last_sender_name":"Hoa Trần","last_at":"2026-12-28T11:00:00+00:00","unread":2,"request":{state}}}]"#
    );
    format!("{}{hoa}", CONVERSATIONS.trim_end().strip_suffix(']').unwrap())
}

pub(super) fn against(routes: &[(&str, u16, &str)]) -> (Headless, Arc<StubNetwork>) {
    let routes = routes.iter().map(|(route, status, body)| on_server(route, answer(*status, body)));
    let network = Arc::new(StubNetwork::new(routes));
    (launch_against(Os::Android, signed_in(), network.clone(), None), network)
}

pub(super) fn sent(network: &StubNetwork, name: &str) -> Vec<serde_json::Value> {
    let requests = network.requests();
    let to = requests.iter().filter(|request| request.url.ends_with(&format!("/rpc/{name}")));
    to.filter_map(|request| match &request.body {
        HttpBody::Bytes(bytes) => serde_json::from_slice(bytes).ok(),
        _ => None,
    })
    .collect()
}

#[test]
fn a_strangers_message_waits_apart_until_it_is_accepted() -> Result<(), String> {
    let list = with_hoa(r#""received""#);
    let (mut app, network) = against(&[
        ("POST /rest/v1/rpc/list_conversations", 200, &list),
        FRIENDS,
        READ,
        HISTORY,
        ("POST /rest/v1/rpc/accept_chat", 204, ""),
    ]);
    app.wait_for("text:Lan")?;
    assert!(app.screen().count("text:Hoa Trần")? == 0, "a stranger is not among the chats");
    app.wait_for("text:1 người chưa kết bạn · 2 tin chưa đọc")?;
    app.press(ENTRY)?;
    app.wait_for("text:Hoa Trần")?;
    app.press("Hoa Trần")?;
    app.wait_for("Hoa Trần chưa kết bạn với bạn. Chấp nhận để trả lời.")?;
    assert!(app.screen().count("text:Nhắn tin")? == 0, "no composer before accepting");
    app.press("role:button[Chấp nhận]")?;
    app.settle();
    assert_eq!(sent(&network, "accept_chat"), [serde_json::json!({ "p_conversation_id": "h1" })]);
    Ok(())
}

#[test]
fn an_accepted_stranger_is_a_chat_like_any_other() -> Result<(), String> {
    let list = with_hoa("null");
    let (mut app, _) = against(&[("POST /rest/v1/rpc/list_conversations", 200, &list), FRIENDS, READ, HISTORY]);
    app.wait_for("text:Hoa Trần")?;
    assert!(!app.shows(ENTRY));
    app.press("Hoa Trần")?;
    app.wait_for("text:Nhắn tin")
}

#[test]
fn accepting_that_fails_is_explained() -> Result<(), String> {
    let list = with_hoa(r#""received""#);
    let (mut app, _) = against(&[
        ("POST /rest/v1/rpc/list_conversations", 200, &list),
        FRIENDS,
        READ,
        HISTORY,
        ("POST /rest/v1/rpc/accept_chat", 400, r#"{"code":"CW005"}"#),
    ]);
    app.wait_for(ENTRY)?;
    app.press(ENTRY)?;
    app.wait_for("text:Hoa Trần")?;
    choose(&mut app, "Chấp nhận");
    app.long_press("Hoa Trần")?;
    app.wait_for("Không tìm thấy, hoặc bạn không còn quyền.")
}

#[test]
fn a_stranger_is_blocked_from_their_chat() -> Result<(), String> {
    let list = with_hoa(r#""received""#);
    let (mut app, network) = against(&[
        ("POST /rest/v1/rpc/list_conversations", 200, &list),
        FRIENDS,
        READ,
        HISTORY,
        ("POST /rest/v1/rpc/set_blocked", 204, ""),
    ]);
    app.wait_for(ENTRY)?;
    app.press(ENTRY)?;
    app.wait_for("text:Hoa Trần")?;
    app.press("Hoa Trần")?;
    app.wait_for("role:button[Chặn]")?;
    choose(&mut app, "Chặn");
    app.press("role:button[Chặn]")?;
    app.wait_for_gone("role:button[Chấp nhận]", SOON)?;
    assert_eq!(sent(&network, "set_blocked"), [serde_json::json!({ "p_user_id": "u9", "p_blocked": true })]);
    Ok(())
}

#[test]
fn who_writes_to_a_stranger_is_told_where_it_goes() -> Result<(), String> {
    let list = with_hoa(r#""sent""#);
    let (mut app, _) = against(&[("POST /rest/v1/rpc/list_conversations", 200, &list), FRIENDS, READ, HISTORY]);
    app.wait_for("text:Hoa Trần")?;
    assert!(!app.shows(ENTRY), "their own request is among the chats");
    app.press("Hoa Trần")?;
    app.wait_for("Hai bạn chưa kết bạn. Người này chỉ thấy tin của bạn trong mục Tin nhắn từ người lạ, cho tới khi họ trả lời.")?;
    app.wait_for("text:Nhắn tin")
}

#[test]
fn who_takes_no_messages_from_strangers_is_not_written_to() -> Result<(), String> {
    let list = with_hoa(r#""closed""#);
    let refused = r#"{"code":"CW021"}"#;
    let (mut app, _) = against(&[
        ("POST /rest/v1/rpc/list_conversations", 200, &list),
        FRIENDS,
        READ,
        HISTORY,
        NO_CALL,
        ("POST /rest/v1/rpc/start_call", 400, refused),
    ]);
    app.wait_for("text:Hoa Trần")?;
    app.press("Hoa Trần")?;
    app.wait_for("Người này không nhận tin nhắn từ người lạ. Kết bạn để nhắn tiếp.")?;
    assert!(app.screen().count("text:Nhắn tin")? == 0);
    app.press("Gọi thoại")?;
    app.wait_for("Người này không nhận cuộc gọi từ người lạ.")
}

#[test]
fn a_refused_first_message_is_explained_on_their_page() -> Result<(), String> {
    let found = r#"[{"id":"u9","username":"hoa","display_name":"Hoa"}]"#;
    let (mut app, network) = against(&[
        LIST,
        FRIENDS,
        ("GET /rest/v1/profiles*", 200, found),
        ("POST /rest/v1/rpc/start_direct_chat", 400, r#"{"code":"CW020"}"#),
    ]);
    open_tab(&mut app, FRIENDS_TAB)?;
    app.type_text("text:Tên người dùng hoặc số điện thoại", "hoa")?;
    app.wait_for("@hoa")?;
    app.press("Trang của Hoa")?;
    app.wait_for("role:button[Nhắn tin]")?;
    app.press("role:button[Nhắn tin]")?;
    app.wait_for("Người này không nhận tin nhắn từ người lạ. Kết bạn trước rồi nhắn.")?;
    assert_eq!(sent(&network, "start_direct_chat"), [serde_json::json!({ "p_user_id": "u9" })]);
    Ok(())
}

#[test]
fn what_strangers_may_do_is_switched() -> Result<(), String> {
    let (mut app, network) =
        against(&[LIST, FRIENDS, SHOWN, RULES, ("POST /rest/v1/rpc/set_stranger_rules", 204, "")]);
    open_tab(&mut app, ACCOUNT)?;
    app.press("role:button[Quyền riêng tư]")?;
    app.wait_for("role:switch[Người lạ nhắn tin cho bạn]")?;
    app.press("role:switch[Người lạ gọi cho bạn]")?;
    app.settle();
    app.press("role:switch[Người lạ nhắn tin cho bạn]")?;
    app.settle();
    let set = |messages: bool, calls: bool| serde_json::json!({ "p_messages": messages, "p_calls": calls });
    assert_eq!(sent(&network, "set_stranger_rules"), [set(true, true), set(false, true)]);
    Ok(())
}
