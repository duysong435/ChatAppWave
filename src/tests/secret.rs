//! Secret chats: what the server is given of them, and what it cannot do.

use super::{strangers::sent, *};
use crate::secret::{
    SHUT,
    seal::{self, About, ChatKey, Public, Seed},
};

/// The user's recovery code, and Lan's.
const MINE: &str = "0W3G-E1R7-0W3G-E1R7-0W3G-E1R7-0W3G-E1R7";
const LANS: &str = "2GM4-G8H0-2GM4-G8H0-2GM4-G8H0-2GM4-G8H0";
const CHAT: &str = "0192d3c4-0000-7000-8000-00000000005e";
const OF_LAN: &str = "0192d3c4-0000-7000-8000-000000000011";
const OF_ME: &str = "0192d3c4-0000-7000-8000-000000000012";

fn public(code: &str) -> String {
    Seed::from_code(code).unwrap().public().text()
}

/// Lan's side of the chat.
fn lan(with: &str) -> ChatKey {
    ChatKey::new(&Seed::from_code(LANS).unwrap(), Public::read(&public(with)).unwrap(), CHAT).unwrap()
}

/// What `sender` said in message `id`, as the server has it.
fn sealed(id: &str, sender: &str, said: &str) -> String {
    lan(MINE).seal(&About { chat: CHAT, message: id, sender }, said).unwrap()
}

fn row(id: &str, seq: i64, sender: &str, body: &str, more: &str) -> String {
    message(id, seq, sender, body, "2026-12-28T10:00:00+00:00", more).replace(r#""conversation_id":"c1""#, &format!(r#""conversation_id":"{CHAT}""#))
}

/// The chats, with a secret one under these keys whose last words are `last`.
fn list(mine: &str, lans: &str, last: &str) -> String {
    let keys = format!(r#""secret_keys":{{"me":"{mine}","u2":"{lans}"}},"#);
    listed(&keys, last)
}

fn listed(keys: &str, last: &str) -> String {
    let secret = format!(
        r#"[{{"id":"{CHAT}","is_group":false,"title":"Lan Bí Mật","is_owner":false,"member_count":2,"peer_id":"u2","peer_read_seq":0,{keys}"last_body":"{last}","last_id":"{OF_LAN}","last_deleted":false,"last_sender_id":"u2","last_sender_name":"Lan","last_at":"2026-12-28T12:00:00+00:00","unread":0}},"#
    );
    CONVERSATIONS.trim_start().replacen('[', &secret, 1)
}

/// What the device keeps: the user's key, if it has it, and the chat's.
fn kept(own: &[&str], lans: &str) -> String {
    let own: Vec<_> = own.iter().map(|code| serde_json::json!({ "code": code, "public": public(code) })).collect();
    serde_json::json!({ "own": own, "chats": { CHAT: { "peer": "u2", "mine": public(MINE), "theirs": lans } } }).to_string()
}

fn with(kept: Option<String>, routes: &[(&str, u16, &str)], folder: Option<&Folder>) -> (Headless, Arc<StubNetwork>, Arc<MemoryStorage>) {
    let kept = kept.map(|kept| ("secret".to_owned(), kept));
    let storage = MemoryStorage::new([("session".to_owned(), SESSION.to_owned())].into_iter().chain(kept));
    let routes = routes.iter().map(|(route, status, body)| on_server(route, answer(*status, body)));
    let network = Arc::new(StubNetwork::new(routes));
    (launch_against(Os::Android, storage.clone(), network.clone(), folder), network, storage)
}

/// The chat open on a device that has the key, with one message of Lan in it.
fn opened(more: &[(&str, u16, &str)], folder: Option<&Folder>) -> Result<(Headless, Arc<StubNetwork>), String> {
    let last = sealed(OF_LAN, "u2", r#"{"body":"Hẹn 8 giờ"}"#);
    let (list, rows) = (list(&public(MINE), &public(LANS), &last), history(&[row(OF_LAN, 1, "u2", &last, "")]));
    let mut routes = more.to_vec();
    routes.extend([("POST /rest/v1/rpc/list_conversations", 200, &*list), FRIENDS, READ, ("GET /rest/v1/messages*", 200, &*rows)]);
    let (mut app, network, _) = with(Some(kept(&[MINE], &public(LANS))), &routes, folder);
    app.wait_for("text:Hẹn 8 giờ")?;
    app.wait_for("text:Lan Bí Mật")?;
    app.press("Lan Bí Mật")?;
    app.wait_for("text:Nhắn tin")?;
    Ok((app, network))
}

/// Everything the app told the server, as text.
fn told(network: &StubNetwork) -> String {
    let bodies = network.requests().into_iter().filter_map(|request| match request.body {
        HttpBody::Bytes(bytes) => Some(String::from_utf8_lossy(&bytes).into_owned()),
        _ => None,
    });
    bodies.collect::<Vec<_>>().join("\n")
}

/// What Lan reads of the message the app sent.
fn read_by_lan(message: &serde_json::Value) -> serde_json::Value {
    let about = About { chat: CHAT, message: message["p_id"].as_str().unwrap(), sender: "me" };
    serde_json::from_str(&lan(MINE).open(&about, message["p_body"].as_str().unwrap()).unwrap()).unwrap()
}

#[test]
fn turning_it_on_shows_the_code_and_tells_the_server_only_the_public_key() -> Result<(), String> {
    let (mut app, network, storage) = with(
        None,
        &[LIST, FRIENDS, ("POST /rest/v1/rpc/my_secret_key", 200, "null"), ("POST /rest/v1/rpc/set_secret_key", 204, "")],
        None,
    );
    open_tab(&mut app, ACCOUNT)?;
    app.press("role:button[Trò chuyện bí mật]")?;
    app.wait_for("role:button[Bật trò chuyện bí mật]")?;
    app.press("role:button[Bật trò chuyện bí mật]")?;
    app.wait_for("role:button[Tôi đã lưu mã]")?;
    let kept: serde_json::Value = serde_json::from_str(&storage.entries()["secret"]).unwrap();
    let code = kept["own"][0]["code"].as_str().unwrap().to_owned();
    app.wait_for(&format!("text:{}\n{}", &code[..19], &code[20..]))?;
    assert_eq!(sent(&network, "set_secret_key"), [serde_json::json!({ "p_key": public(&code), "p_old": null })]);
    assert!(!told(&network).contains(&code[..9]), "the code stays on the device");
    app.press("role:button[Tôi đã lưu mã]")?;
    app.wait_for("role:button[Hiện mã khôi phục]")
}

#[test]
fn a_key_the_server_refuses_is_not_kept() -> Result<(), String> {
    let refused = r#"{"code":"CW044","message":"another key"}"#;
    let (mut app, _, storage) = with(
        None,
        &[LIST, FRIENDS, ("POST /rest/v1/rpc/my_secret_key", 200, "null"), ("POST /rest/v1/rpc/set_secret_key", 400, refused)],
        None,
    );
    open_tab(&mut app, ACCOUNT)?;
    app.press("role:button[Trò chuyện bí mật]")?;
    app.wait_for("role:button[Bật trò chuyện bí mật]")?;
    app.press("role:button[Bật trò chuyện bí mật]")?;
    app.wait_for("Khóa trò chuyện bí mật của bạn đã đổi trên máy khác. Mở Tài khoản, Trò chuyện bí mật để xem lại.")?;
    assert!(storage.entries()["secret"].contains(r#""own":[]"#));
    Ok(())
}

#[test]
fn the_server_gets_nothing_it_could_read() -> Result<(), String> {
    let (mut app, network) = opened(&[("POST /rest/v1/rpc/send_message", 500, "{}")], None)?;
    assert!(app.screen().count("role:button[Gọi thoại]")? == 0, "calls are not for a secret chat");
    write(&mut app, "Mật khẩu két là 4711")?;
    app.wait_until("it is sent", SOON, |_| !sent(&network, "send_message").is_empty())?;
    let message = &sent(&network, "send_message")[0];
    assert_eq!(read_by_lan(message)["body"], "Mật khẩu két là 4711");
    assert!(message["p_body"].as_str().unwrap().starts_with("wave1:"));
    assert!(message["p_reply_to"].is_null() && message["p_attachment"].is_null());
    assert!(!told(&network).contains("4711"), "nowhere in the open");
    Ok(())
}

#[test]
fn a_reply_says_what_it_answers_to_the_other_one_only() -> Result<(), String> {
    let (mut app, network) = opened(&[("POST /rest/v1/rpc/send_message", 500, "{}")], None)?;
    app.long_press("text:Hẹn 8 giờ")?;
    app.wait_for("role:button[Trả lời]")?;
    for left_out in ["Chuyển tiếp", "Lưu lại", "Nhắc tôi", "Đánh dấu sao", "Ghim", "👍"] {
        assert_eq!(app.screen().count(&format!("role:button[{left_out}]"))?, 0, "{left_out}");
    }
    app.press("role:button[Trả lời]")?;
    write(&mut app, "Ừ")?;
    app.wait_until("it is sent", SOON, |_| !sent(&network, "send_message").is_empty())?;
    let message = &sent(&network, "send_message")[0];
    assert!(message["p_reply_to"].is_null());
    assert_eq!(read_by_lan(message)["reply_to"], OF_LAN);
    Ok(())
}

#[test]
fn a_file_is_sealed_with_its_name() -> Result<(), String> {
    let folder = Folder::new();
    let (mut app, network) = opened(
        &[("POST /storage/v1/object/chat-media/*", 200, "{}"), ("POST /rest/v1/rpc/send_message", 500, "{}")],
        Some(&folder),
    )?;
    app.press("role:button[Gửi ảnh, video hoặc file]")?;
    assert_eq!(app.screen().count("role:button[Hẹn giờ gửi]")?, 0);
    app.press("role:button[File]")?;
    app.wait_until("it is sent", SOON, |_| !sent(&network, "send_message").is_empty())?;
    let message = &sent(&network, "send_message")[0];
    let id = message["p_id"].as_str().unwrap();
    let length = "document".len() + seal::OVERHEAD;
    assert_eq!(
        message["p_attachment"],
        serde_json::json!({
            "kind": "file", "path": format!("{CHAT}/{id}"), "name": "secret", "size": length as f64,
            "mime": "application/octet-stream",
        })
    );
    let file = &read_by_lan(message)["file"];
    assert_eq!((file["name"].as_str(), file["mime"].as_str()), (Some("cv.pdf"), Some("application/pdf")));
    let upload = network.requests().into_iter().find(|request| request.url.contains("/object/chat-media/")).unwrap();
    assert!(upload.headers.iter().any(|(name, value)| name == "Content-Type" && value == "application/octet-stream"));
    let HttpBody::Bytes(stored) = upload.body else {
        panic!("no bytes");
    };
    assert_eq!(seal::open_file(file["key"].as_str().unwrap(), id, stored.to_vec()).unwrap(), b"document");
    let told = told(&network);
    assert!(!told.contains("document") && !told.contains("cv.pdf") && !told.contains(file["key"].as_str().unwrap()));
    Ok(())
}

#[test]
fn a_file_of_the_other_one_is_opened_and_saved() -> Result<(), String> {
    let folder = Folder::new();
    let key = seal::file_key().unwrap();
    let said = format!(r#"{{"file":{{"kind":"file","path":"x","name":"hợp đồng.pdf","size":7,"mime":"application/pdf","key":"{key}"}}}}"#);
    let last = sealed(OF_LAN, "u2", &said);
    let (list, rows) = (list(&public(MINE), &public(LANS), &last), history(&[row(OF_LAN, 1, "u2", &last, "")]));
    let routes = [("POST /rest/v1/rpc/list_conversations", 200, &*list), FRIENDS, READ, ("GET /rest/v1/messages*", 200, &*rows)];
    let mut stored = answer(200, "");
    stored.body = seal::seal_file(&key, OF_LAN, "bí mật".as_bytes().to_vec()).unwrap();
    let routes = routes.iter().map(|(route, status, body)| on_server(route, answer(*status, body)));
    let file = on_server(&format!("GET /storage/v1/object/authenticated/chat-media/{CHAT}/{OF_LAN}"), stored);
    let network = Arc::new(StubNetwork::new(routes.chain([file])));
    let storage = MemoryStorage::new([("session".to_owned(), SESSION.to_owned()), ("secret".to_owned(), kept(&[MINE], &public(LANS)))]);
    let mut app = launch_against(Os::Android, storage, network, Some(&folder));
    app.wait_for("text:📎 hợp đồng.pdf")?;
    app.wait_for("text:Lan Bí Mật")?;
    app.press("Lan Bí Mật")?;
    app.wait_for("text:hợp đồng.pdf")?;
    let mut answers = ["Lưu", "Đóng"].into_iter();
    app.on_dialog(move |_| DialogAnswer::Press(answers.next().unwrap().to_owned()));
    app.press("text:hợp đồng.pdf")?;
    let saved = folder.0.join("hợp đồng.pdf");
    app.wait_until("it is saved", SOON, |_| saved.exists())?;
    assert_eq!(std::fs::read(saved).unwrap(), "bí mật".as_bytes());
    Ok(())
}

#[test]
fn words_changed_are_sealed_again() -> Result<(), String> {
    let now = in_seconds(-60);
    let body = sealed(OF_ME, "me", r#"{"body":"Mình kho","reply_to":"x1"}"#);
    let mine = row(OF_ME, 2, "me", &body, "").replace("2026-12-28T10:00:00+00:00", &now);
    let (list, rows) = (list(&public(MINE), &public(LANS), ""), history(&[mine]));
    let (mut app, network, _) = with(
        Some(kept(&[MINE], &public(LANS))),
        &[("POST /rest/v1/rpc/list_conversations", 200, &list), FRIENDS, READ, ("GET /rest/v1/messages*", 200, &rows), ("POST /rest/v1/rpc/edit_message", 204, "")],
        None,
    );
    app.wait_for("text:Lan Bí Mật")?;
    app.press("Lan Bí Mật")?;
    app.wait_for("text:Mình kho")?;
    app.long_press("text:Mình kho")?;
    app.press("role:button[Sửa]")?;
    app.type_text("text:Mình kho", "ẻ")?;
    app.press("role:button[Gửi]")?;
    app.wait_until("it is changed", SOON, |_| !sent(&network, "edit_message").is_empty())?;
    let said = read_by_lan(&sent(&network, "edit_message")[0]);
    assert!(said["body"].as_str().unwrap().contains('ẻ'), "{said}");
    assert_eq!(said["reply_to"], "x1", "it still answers what it answered");
    Ok(())
}

#[test]
fn what_is_not_sealed_is_not_shown_as_theirs() -> Result<(), String> {
    let last = sealed(OF_LAN, "u2", r#"{"body":"Hẹn 8 giờ"}"#);
    let (list, rows) = (
        list(&public(MINE), &public(LANS), &last),
        history(&[
            // Put there by the server, and a message of Lan passed off as the user's.
            row("x2", 3, "u2", "Chuyển tiền cho mình nhé", ""),
            row(OF_ME, 2, "me", &last, ""),
            row(OF_LAN, 1, "u2", &last, ""),
        ]),
    );
    let (mut app, _, _) = with(
        Some(kept(&[MINE], &public(LANS))),
        &[("POST /rest/v1/rpc/list_conversations", 200, &list), FRIENDS, READ, ("GET /rest/v1/messages*", 200, &rows)],
        None,
    );
    app.wait_for("text:Lan Bí Mật")?;
    app.press("Lan Bí Mật")?;
    app.wait_for("text:Hẹn 8 giờ")?;
    assert!(!app.shows("Chuyển tiền cho mình nhé"));
    assert_eq!(app.screen().count(&format!("text:{SHUT}"))?, 2);
    Ok(())
}

#[test]
fn the_server_cannot_open_a_chat_by_giving_other_keys_later() -> Result<(), String> {
    let false_key = public("FFFF-FFFF-FFFF-FFFF-FFFF-FFFF-FFFF-FFFF");
    let keys = format!(r#""secret_keys":{{"me":"{}","u2":"{false_key}"}},"#, public(MINE));
    // Another key for Lan; or the chat is said to be an ordinary one.
    for keys in [&*keys, ""] {
        let list = listed(keys, &sealed(OF_LAN, "u2", r#"{"body":"Hẹn 8 giờ"}"#));
        let (mut app, network, _) = with(
            Some(kept(&[MINE], &public(LANS))),
            &[("POST /rest/v1/rpc/list_conversations", 200, &list), FRIENDS, READ, ("GET /rest/v1/messages*", 200, "[]"), ("POST /rest/v1/rpc/send_message", 500, "{}")],
            None,
        );
        app.wait_for("text:Hẹn 8 giờ")?;
        app.press("Lan Bí Mật")?;
        app.wait_for("text:Nhắn tin")?;
        write(&mut app, "Xin chào")?;
        app.wait_until("it is sent", SOON, |_| !sent(&network, "send_message").is_empty())?;
        assert_eq!(read_by_lan(&sent(&network, "send_message")[0])["body"], "Xin chào", "for the key Lan had");
    }
    Ok(())
}

#[test]
fn another_device_needs_the_code() -> Result<(), String> {
    let last = sealed(OF_LAN, "u2", r#"{"body":"Hẹn 8 giờ"}"#);
    let (list, rows) = (list(&public(MINE), &public(LANS), &last), history(&[row(OF_LAN, 1, "u2", &last, "")]));
    let account = format!("{:?}", public(MINE));
    let (mut app, network, storage) = with(
        None,
        &[("POST /rest/v1/rpc/list_conversations", 200, &list), FRIENDS, READ, ("GET /rest/v1/messages*", 200, &rows), ("POST /rest/v1/rpc/my_secret_key", 200, &account)],
        None,
    );
    app.wait_for(&format!("text:{SHUT}"))?;
    app.wait_for("text:Lan Bí Mật")?;
    app.press("Lan Bí Mật")?;
    app.wait_for("role:button[Nhập mã khôi phục]")?;
    assert_eq!(app.screen().count("text:Nhắn tin")?, 0, "nothing can be written without the key");
    app.press("role:button[Nhập mã khôi phục]")?;
    app.type_text("text:Mã 32 chữ và số", LANS)?;
    app.press("role:button[Mở khóa]")?;
    app.wait_for("Mã này không đúng. Mã có 32 chữ và số.")?;
    assert!(!storage.entries()["secret"].contains(LANS));
    app.back()?;
    app.press("role:button[Nhập mã khôi phục]")?;
    app.type_text("text:Mã 32 chữ và số", &MINE.to_lowercase())?;
    app.press("role:button[Mở khóa]")?;
    app.wait_for("role:button[Hiện mã khôi phục]")?;
    assert!(!told(&network).to_uppercase().contains(&MINE[..9]), "the code stays on the device");
    app.back()?;
    app.wait_for("text:Hẹn 8 giờ")?;
    app.wait_for("text:Nhắn tin")
}

#[test]
fn a_secret_chat_begins_on_a_friends_page() -> Result<(), String> {
    let (chat, account) = (format!("{CHAT:?}"), format!("{:?}", public(MINE)));
    let list = list(&public(MINE), &public(LANS), &sealed(OF_LAN, "u2", r#"{"body":"Hẹn 8 giờ"}"#));
    let about = r#"[{"id":"u2","username":"lan","display_name":"Lan","bio":""}]"#;
    for (status, body, then) in [
        (200, &*chat, "text:Nhắn tin"),
        (400, r#"{"code":"CW042"}"#, "Người này chưa bật trò chuyện bí mật. Nhờ họ bật trong Tài khoản, Trò chuyện bí mật."),
    ] {
        let (mut app, network, _) = with(
            Some(kept(&[MINE], &public(LANS))),
            &[
                ("POST /rest/v1/rpc/list_conversations", 200, &list), FRIENDS, READ, ("GET /rest/v1/messages*", 200, "[]"),
                ("GET /rest/v1/profiles*", 200, about), ("POST /rest/v1/rpc/my_secret_key", 200, &account),
                ("POST /rest/v1/rpc/start_secret_chat", status, body),
            ],
            None,
        );
        open_tab(&mut app, FRIENDS_TAB)?;
        app.press("Trang của Lan")?;
        app.wait_for("role:button[Thêm]")?;
        choose(&mut app, "Trò chuyện bí mật");
        app.press("role:button[Thêm]")?;
        app.wait_for(then)?;
        assert_eq!(sent(&network, "start_secret_chat"), [serde_json::json!({ "p_user_id": "u2", "p_key": public(MINE) })]);
    }
    Ok(())
}

#[test]
fn a_chat_the_server_names_instead_is_not_opened() -> Result<(), String> {
    let account = format!("{:?}", public(MINE));
    let about = r#"[{"id":"u2","username":"lan","display_name":"Lan"}]"#;
    // Its ordinary one: what is written there the server can read.
    let (mut app, ..) = with(
        Some(serde_json::json!({ "own": [{ "code": MINE, "public": public(MINE) }], "chats": {} }).to_string()),
        &[
            LIST, FRIENDS, READ, ("GET /rest/v1/messages*", 200, "[]"), ("GET /rest/v1/profiles*", 200, about),
            ("POST /rest/v1/rpc/my_secret_key", 200, &account), ("POST /rest/v1/rpc/start_secret_chat", 200, r#""c1""#),
        ],
        None,
    );
    open_tab(&mut app, FRIENDS_TAB)?;
    app.press("Trang của Lan")?;
    app.wait_for("role:button[Thêm]")?;
    choose(&mut app, "Trò chuyện bí mật");
    app.press("role:button[Thêm]")?;
    app.wait_for("Máy chủ không mở đúng cuộc trò chuyện bí mật. Hãy thử lại sau.")
}

#[test]
fn another_key_of_a_friend_is_told_until_it_was_compared() -> Result<(), String> {
    let new = public("2222-2222-2222-2222-2222-2222-2222-2222");
    let mut before: serde_json::Value = serde_json::from_str(&kept(&[MINE], &public(LANS))).unwrap();
    before["chats"] = serde_json::json!({ "older": { "peer": "u2", "mine": public(MINE), "theirs": public(LANS) } });
    let list = list(&public(MINE), &new, "");
    let (mut app, _, storage) = with(
        Some(before.to_string()),
        &[("POST /rest/v1/rpc/list_conversations", 200, &list), FRIENDS, READ, ("GET /rest/v1/messages*", 200, "[]")],
        None,
    );
    app.wait_for("text:Lan Bí Mật")?;
    app.press("Lan Bí Mật")?;
    app.wait_for("Khóa của người này đã đổi. Chạm để so mã an toàn.")?;
    app.press("Khóa của người này đã đổi. Chạm để so mã an toàn.")?;
    let digits = seal::safety_code(Public::read(&public(MINE)).unwrap(), Public::read(&new).unwrap());
    let groups: Vec<&str> = digits.split(' ').collect();
    app.wait_for(&groups.chunks(4).map(|line| line.join("  ")).collect::<Vec<_>>().join("\n"))?;
    app.press("role:button[Hai mã giống nhau]")?;
    app.back()?;
    app.wait_for_gone("Khóa của người này đã đổi. Chạm để so mã an toàn.", SOON)?;
    assert!(storage.entries()["secret"].contains(r#""compared":true"#));
    Ok(())
}

#[test]
fn signing_out_takes_the_keys_and_says_so_first() -> Result<(), String> {
    let (mut app, _, storage) = with(Some(kept(&[MINE], &public(LANS))), &[LIST, FRIENDS], None);
    open_tab(&mut app, ACCOUNT)?;
    app.on_dialog(|dialog| {
        let asked = format!("{:?} {:?}", dialog.title, dialog.message);
        assert!(asked.contains("mã khôi phục"), "{asked}");
        DialogAnswer::Press("Đăng xuất".to_owned())
    });
    app.press("role:button[Đăng xuất]")?;
    app.wait_until("the keys are gone", SOON, |_| !storage.entries().contains_key("secret"))
}
