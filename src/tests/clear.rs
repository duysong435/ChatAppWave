//! Deleting a chat of two for oneself or for both, and bringing it back.

use std::sync::Mutex;

use nsh_testing::{StubHandler, StubRoute};

use super::{strangers::sent, *};

const MORE: &str = "role:button[Chi tiết]";
const DELETE: &str = "role:button[Xóa cuộc trò chuyện]";
const RESTORE: &str = "role:button[Nhờ khôi phục]";

/// A server where the chat with Lan is as `state` says, by the fields that the
/// list has of it. `after`: what a call of that name makes of them.
struct Server {
    app: Headless,
    network: Arc<StubNetwork>,
}

fn list(state: &serde_json::Value) -> String {
    let mut list: serde_json::Value = serde_json::from_str(CONVERSATIONS).unwrap();
    for (key, value) in state.as_object().unwrap() {
        list[0][key] = value.clone();
    }
    list.to_string()
}

fn server(state: serde_json::Value, after: &[(&'static str, serde_json::Value)]) -> Server {
    let state = Arc::new(Mutex::new(state));
    let listed = state.clone();
    let conversations: StubHandler =
        Arc::new(move |_, reply| reply.send(answer(200, &list(&listed.lock().unwrap()))));
    // The policies keep the deleted ones from the app.
    let kept = state.clone();
    let messages: StubHandler = Arc::new(move |_, reply| {
        let hidden = kept.lock().unwrap()["cleared_seq"].as_i64().unwrap_or(0) > 0;
        reply.send(answer(200, if hidden { "[]" } else { MESSAGES }));
    });
    let mut routes = vec![
        (format!("POST {SERVER}/rest/v1/rpc/list_conversations"), StubRoute::Handler(conversations)),
        (format!("GET {SERVER}/rest/v1/messages*"), StubRoute::Handler(messages)),
    ];
    for (route, status, body) in [FRIENDS, READ] {
        let (route, response) = on_server(route, answer(status, body));
        routes.push((route, StubRoute::Response(response)));
    }
    for (name, next) in after {
        let (state, next) = (state.clone(), next.clone());
        let change: StubHandler = Arc::new(move |_, reply| {
            *state.lock().unwrap() = next.clone();
            reply.send(answer(204, ""));
        });
        routes.push((format!("POST {SERVER}/rest/v1/rpc/{name}"), StubRoute::Handler(change)));
    }
    let network = Arc::new(StubNetwork::new(routes));
    let app = launch_against(Os::Android, signed_in(), network.clone(), None);
    Server { app, network }
}

/// What the list has of a chat that was deleted: nothing of its last message.
fn cleared(more: &serde_json::Value) -> serde_json::Value {
    let mut state = serde_json::json!({
        "cleared_seq": 1, "can_restore": true, "unread": 0,
        "last_body": null, "last_sender_id": null, "last_sender_name": null,
    });
    state.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    state
}

fn plain() -> serde_json::Value {
    serde_json::json!({})
}

#[test]
fn a_chat_is_deleted_for_oneself_and_leaves_the_list() -> Result<(), String> {
    let mut server = server(plain(), &[("clear_chat", cleared(&plain()))]);
    let app = &mut server.app;
    open_lan(app)?;
    app.press(MORE)?;
    choose(app, "Chỉ xóa ở phía tôi");
    app.press(DELETE)?;
    app.wait_for("text:Nhóm Hè")?;
    app.wait_for_gone("text:Lan", SOON)?;
    assert_eq!(sent(&server.network, "clear_chat"), [serde_json::json!({ "p_conversation_id": "c1", "p_both": false })]);
    Ok(())
}

#[test]
fn nothing_is_deleted_without_an_answer() -> Result<(), String> {
    let mut server = server(plain(), &[("clear_chat", cleared(&plain()))]);
    let app = &mut server.app;
    open_lan(app)?;
    app.press(MORE)?;
    choose(app, "Hủy");
    app.press(DELETE)?;
    app.settle();
    assert!(sent(&server.network, "clear_chat").is_empty());
    app.back()?;
    app.wait_for("Khỏe không?")
}

#[test]
fn deleting_for_both_asks_the_other_one_and_can_be_withdrawn() -> Result<(), String> {
    let waits = cleared(&serde_json::json!({ "my_ask": "erase" }));
    let mut server = server(plain(), &[("clear_chat", waits), ("withdraw_chat_ask", cleared(&plain()))]);
    let app = &mut server.app;
    app.wait_for("Lan")?;
    let mut asked = 0;
    app.on_dialog(move |_| {
        asked += 1;
        DialogAnswer::Press(if asked == 1 { "Xóa cuộc trò chuyện" } else { "Xóa ở cả hai phía" }.to_owned())
    });
    app.long_press("Lan")?;
    app.wait_for_gone("text:Lan", SOON)?;
    assert_eq!(sent(&server.network, "clear_chat"), [serde_json::json!({ "p_conversation_id": "c1", "p_both": true })]);
    // A search still finds it.
    app.type_text("text:Tìm kiếm", "lan")?;
    app.wait_for("text:Tin nhắn đã xóa")?;
    app.press("text:Tin nhắn đã xóa")?;
    app.wait_for("Đang chờ Lan đồng ý xóa ở cả hai phía.")?;
    app.wait_for("Không còn tin nhắn nào ở đây.")?;
    app.press("role:button[Hủy yêu cầu]")?;
    app.wait_for(RESTORE)
}

#[test]
fn what_was_deleted_is_asked_for_and_comes_back() -> Result<(), String> {
    let waits = cleared(&serde_json::json!({ "my_ask": "restore" }));
    let mut server = server(cleared(&plain()), &[("ask_restore", waits), ("withdraw_chat_ask", plain())]);
    let app = &mut server.app;
    app.type_text("text:Tìm kiếm", "lan")?;
    app.press("text:Tin nhắn đã xóa")?;
    app.press(RESTORE)?;
    app.wait_for("Đang chờ Lan đồng ý khôi phục tin nhắn.")?;
    assert!(!app.shows("Khỏe không?"));
    // Lan says yes: the next list has the chat as it was.
    app.press("role:button[Hủy yêu cầu]")?;
    app.wait_for("Khỏe không?")?;
    assert!(!app.shows("Không còn tin nhắn nào ở đây."));
    Ok(())
}

#[test]
fn the_other_one_agrees_to_delete_everything() -> Result<(), String> {
    let asks = serde_json::json!({ "their_ask": "erase" });
    let gone = cleared(&serde_json::json!({ "can_restore": false }));
    let mut server = server(asks, &[("answer_chat_ask", gone)]);
    let app = &mut server.app;
    app.wait_for("text:Xin xóa ở cả hai phía")?;
    open_lan(app)?;
    app.wait_for("Lan muốn xóa toàn bộ tin nhắn ở cả hai phía.")?;
    choose(app, "Hủy");
    app.press("role:button[Đồng ý]")?;
    app.settle();
    assert!(sent(&server.network, "answer_chat_ask").is_empty(), "it asks first");
    choose(app, "Xóa hết");
    app.press("role:button[Đồng ý]")?;
    app.wait_for_gone("Khỏe không?", SOON)?;
    app.wait_for("Không còn tin nhắn nào ở đây.")?;
    assert!(!app.shows(RESTORE), "nothing is left to bring back");
    assert_eq!(
        sent(&server.network, "answer_chat_ask"),
        [serde_json::json!({ "p_conversation_id": "c1", "p_kind": "erase", "p_accept": true })]
    );
    Ok(())
}

#[test]
fn bringing_back_can_be_refused() -> Result<(), String> {
    let mut server = server(serde_json::json!({ "their_ask": "restore" }), &[("answer_chat_ask", plain())]);
    let app = &mut server.app;
    app.wait_for("text:Nhờ bạn khôi phục tin nhắn")?;
    open_lan(app)?;
    app.press("role:button[Từ chối]")?;
    app.wait_for_gone("role:button[Từ chối]", SOON)?;
    app.wait_for("Khỏe không?")?;
    assert_eq!(
        sent(&server.network, "answer_chat_ask"),
        [serde_json::json!({ "p_conversation_id": "c1", "p_kind": "restore", "p_accept": false })]
    );
    Ok(())
}

#[test]
fn a_refusal_and_an_error_are_told() -> Result<(), String> {
    let refused = cleared(&serde_json::json!({ "my_ask": "restore", "my_ask_declined": true }));
    let state = list(&refused);
    let mut app = start(true, &[
        ("POST /rest/v1/rpc/list_conversations", 200, &state),
        FRIENDS,
        ("GET /rest/v1/messages*", 200, "[]"),
        ("POST /rest/v1/rpc/ask_restore", 400, r#"{"code":"CW027"}"#),
    ]);
    app.type_text("text:Tìm kiếm", "lan")?;
    app.press("text:Tin nhắn đã xóa")?;
    app.wait_for("Lan đã từ chối khôi phục. Bạn nhờ lại được sau một ngày.")?;
    app.press(RESTORE)?;
    app.wait_for("Người này vừa từ chối. Thử lại sau một ngày.")
}

/// The copy on the device goes too, also when somebody else did it.
#[test]
fn a_device_forgets_what_was_deleted_elsewhere() -> Result<(), String> {
    let storage = signed_in();
    let mut app = launch(storage.clone(), &[LIST, FRIENDS, READ, HISTORY]);
    open_lan(&mut app)?;
    let kept = |storage: &MemoryStorage| storage.entries().get("chat:thread:c1").is_some_and(|rows| rows.contains("Khỏe"));
    assert!(kept(&storage));
    drop(app);
    let state = list(&cleared(&plain()));
    let mut app = launch(storage.clone(), &[("POST /rest/v1/rpc/list_conversations", 200, &state), FRIENDS]);
    app.wait_for_gone("text:Lan", SOON)?;
    assert!(!kept(&storage));
    Ok(())
}

#[test]
fn a_group_is_not_deleted_this_way() -> Result<(), String> {
    let mut server = server(serde_json::json!({ "their_ask": "erase", "is_group": true }), &[]);
    open_lan(&mut server.app)?;
    server.app.press(MORE)?;
    server.app.settle();
    assert!(!server.app.shows(DELETE));
    Ok(())
}

#[test]
fn somebody_blocked_is_asked_for_nothing() -> Result<(), String> {
    let mut app = start(true, &[
        ("POST /rest/v1/rpc/list_conversations", 200, &list(&cleared(&plain()))),
        ("POST /rest/v1/rpc/list_people", 200, &PEOPLE.replacen("friend", "blocked", 1)),
        ("GET /rest/v1/messages*", 200, "[]"),
    ]);
    app.type_text("text:Tìm kiếm", "lan")?;
    app.press("text:Tin nhắn đã xóa")?;
    app.wait_for("role:button[Bỏ chặn]")?;
    assert!(!app.shows(RESTORE));
    app.press(MORE)?;
    let offered = Arc::new(Mutex::new(Vec::new()));
    let seen = offered.clone();
    app.on_dialog(move |dialog| {
        seen.lock().unwrap().push(format!("{dialog:?}"));
        DialogAnswer::Press("Hủy".to_owned())
    });
    app.press(DELETE)?;
    app.settle();
    let offered = offered.lock().unwrap().join("");
    assert!(offered.contains("Chỉ xóa ở phía tôi") && !offered.contains("Xóa ở cả hai phía"), "{offered}");
    Ok(())
}
