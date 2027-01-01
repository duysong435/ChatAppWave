//! The servers that carry a call where its devices cannot reach each other.

use serde_json::{Value, json};

use super::{strangers::against, *};

const CARRIED: (&str, u16, &str) = (
    "POST /functions/v1/turn*",
    200,
    r#"{"servers":[{"urls":["turn:turn.example:3478?transport=udp"],"username":"u","credential":"c"}]}"#,
);

/// For which calls the app asked for them.
fn asked(network: &StubNetwork) -> Vec<Value> {
    let requests = network.requests();
    let to = requests.iter().filter(|request| request.url.contains("/functions/v1/turn?"));
    to.filter_map(|request| match &request.body {
        HttpBody::Bytes(bytes) => serde_json::from_slice(bytes).ok(),
        _ => None,
    })
    .collect()
}

#[test]
fn a_call_that_rings_already_has_who_carries_it() -> Result<(), String> {
    let (mut app, network) = against(&[
        LIST,
        FRIENDS,
        CARRIED,
        ("POST /rest/v1/rpc/incoming_call", 200, RINGING),
        ("POST /rest/v1/rpc/follow_call", 200, r#"{"state":"ringing","signals":[]}"#),
    ]);
    app.wait_for("Gọi video cho bạn")?;
    until(&mut app, "the app asks who carries the call", || !asked(&network).is_empty())?;
    assert_eq!(asked(&network), [json!({ "call": "k1", "seat": null })]);
    Ok(())
}

#[test]
fn a_group_call_asks_with_the_users_seat() -> Result<(), String> {
    let (mut app, network) = against(&[
        LIST,
        FRIENDS,
        NO_CALL,
        CARRIED,
        ("POST /rest/v1/rpc/my_group_calls", 200, GROUP_RINGS),
        ("POST /rest/v1/rpc/join_group_call", 200, "5"),
        ("POST /rest/v1/rpc/follow_group_call", 200, WITH_LAN),
    ]);
    app.wait_for("Lan gọi video nhóm")?;
    assert!(asked(&network).is_empty(), "nobody is in the call yet");
    app.press("text:Nghe")?;
    until(&mut app, "the app asks who carries the call", || !asked(&network).is_empty())?;
    assert_eq!(asked(&network), [json!({ "call": null, "seat": 5 })]);
    Ok(())
}

/// Most calls need nobody to carry them.
#[test]
fn a_call_goes_on_when_nobody_carries_it() -> Result<(), String> {
    for (status, body) in [(502, r#"{"code":"no_server"}"#), (200, r#"{"servers":[]}"#)] {
        let (mut app, network) = against(&[
            LIST,
            FRIENDS,
            ("POST /functions/v1/turn*", status, body),
            ("POST /rest/v1/rpc/incoming_call", 200, RINGING),
            ("POST /rest/v1/rpc/follow_call", 200, r#"{"state":"ringing","signals":[]}"#),
            ("POST /rest/v1/rpc/answer_call", 204, ""),
        ]);
        app.wait_for("Gọi video cho bạn")?;
        until(&mut app, "the app asks who carries the call", || !asked(&network).is_empty())?;
        app.press("text:Nghe")?;
        app.wait_for("Đang kết nối…")?;
        app.wait_for("text:Đổi camera")?;
    }
    Ok(())
}
