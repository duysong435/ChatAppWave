//! New messages as they are stored, over Supabase Realtime's WebSocket.
//! Runs on a thread of its own and reconnects until its token channel closes.

use std::time::Duration;

use async_channel::{Receiver, Sender};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::time::{MissedTickBehavior, interval, sleep, timeout};
use tokio_tungstenite::{connect_async, tungstenite::Message as Frame};

use super::db::Row;
use crate::config;

const TOPIC: &str = "realtime:chatwave";
const HEARTBEAT: Duration = Duration::from_secs(25);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, PartialEq)]
pub(crate) enum Event {
    /// Listening from now on; what came before must be fetched.
    Subscribed,
    Inserted(Row),
    /// A stored message that only the server can tell all of, as its text is
    /// encrypted: its id, and whether it is new.
    Sealed { id: String, new: bool },
    /// A message was taken back.
    Updated(Row),
    /// Friends, conversations or members changed.
    Changed,
    /// Somebody is writing.
    Typing { conversation: String, user: String },
    /// Something about this call changed; the server says what.
    Call(String),
    /// Friends sent pictures, or the user's own changed.
    Snaps,
    /// The connection is gone; another attempt follows.
    Lost,
}

/// Starts listening. Each token received replaces the last, also on an open
/// connection; closing `tokens` or dropping the event receiver ends it.
/// `user` is whose tokens they are: they also hear what is told to them alone.
pub(crate) fn start(user: &str, tokens: Receiver<String>, events: Sender<Event>) {
    let personal = format!("realtime:user:{user}");
    let run = move || {
        // Two crypto providers may be linked: name one. An error means that
        // one was installed already, which serves as well. rustls deprecates
        // ring for lacking post-quantum key exchange; its successor needs a C
        // toolchain for every phone target.
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(runtime) => runtime.block_on(run(&personal, tokens, events)),
            Err(error) => log::error!("realtime: no runtime: {error}"),
        }
    };
    if let Err(error) = std::thread::Builder::new().name("realtime".into()).spawn(run) {
        log::error!("realtime: no thread: {error}");
    }
}

/// Why a connection ended.
enum End {
    /// The app no longer listens.
    Finished,
    Lost { was_subscribed: bool },
}

async fn run(personal: &str, tokens: Receiver<String>, events: Sender<Event>) {
    let Ok(mut token) = tokens.recv().await else {
        return;
    };
    let mut attempt = 0_u32;
    loop {
        while let Ok(newer) = tokens.try_recv() {
            token = newer;
        }
        match listen(personal, &mut token, &tokens, &events).await {
            End::Finished => return,
            End::Lost { was_subscribed: true } => attempt = 0,
            End::Lost { .. } => attempt += 1,
        }
        if events.send(Event::Lost).await.is_err() {
            return;
        }
        let delay = Duration::from_secs(1 << attempt.min(5));
        tokio::select! {
            () = sleep(delay) => {}
            newer = tokens.recv() => match newer {
                Ok(newer) => token = newer,
                Err(_) => return,
            },
        }
    }
}

async fn listen(
    personal: &str,
    token: &mut String,
    tokens: &Receiver<String>,
    events: &Sender<Event>,
) -> End {
    let mut was_subscribed = false;
    let url = format!(
        "{}/realtime/v1/websocket?apikey={}&vsn=1.0.0",
        config::base_url().replacen("http", "ws", 1),
        config::SUPABASE_KEY
    );
    let mut socket = match timeout(CONNECT_TIMEOUT, connect_async(url)).await {
        Ok(Ok((socket, _))) => socket,
        Ok(Err(error)) => {
            log::warn!("realtime: cannot connect: {error}");
            return End::Lost { was_subscribed };
        }
        Err(_) => return End::Lost { was_subscribed },
    };
    for join in [join(token), join_personal(personal, token)] {
        if socket.send(frame(&join)).await.is_err() {
            return End::Lost { was_subscribed };
        }
    }

    let mut heartbeat = interval(HEARTBEAT);
    heartbeat.set_missed_tick_behavior(MissedTickBehavior::Delay);
    heartbeat.tick().await; // The first tick is immediate.
    let mut unanswered = false;
    // The user's own topic can go down alone; messages do not depend on it.
    let mut personal_down = false;
    loop {
        tokio::select! {
            incoming = socket.next() => {
                let text = match incoming {
                    Some(Ok(Frame::Text(text))) => text,
                    Some(Ok(Frame::Close(_)) | Err(_)) | None => return End::Lost { was_subscribed },
                    Some(Ok(_)) => continue,
                };
                let event = match parse(text.as_str(), personal) {
                    Incoming::HeartbeatReply => {
                        unanswered = false;
                        continue;
                    }
                    Incoming::Subscribed => {
                        was_subscribed = true;
                        Event::Subscribed
                    }
                    Incoming::Inserted(row) => Event::Inserted(row),
                    Incoming::Updated(row) => Event::Updated(row),
                    Incoming::Sealed { id, new } => Event::Sealed { id, new },
                    Incoming::Changed => Event::Changed,
                    Incoming::Typing { conversation, user } => Event::Typing { conversation, user },
                    Incoming::Call(id) => Event::Call(id),
                    Incoming::Snaps => Event::Snaps,
                    Incoming::PersonalDown => {
                        personal_down = true;
                        continue;
                    }
                    Incoming::Failed(reason) => {
                        log::warn!("realtime: {reason}");
                        return End::Lost { was_subscribed };
                    }
                    Incoming::Other => continue,
                };
                if events.send(event).await.is_err() {
                    return End::Finished;
                }
            }
            _ = heartbeat.tick() => {
                // No answer to the last one, or never subscribed: a dead link.
                if unanswered || !was_subscribed {
                    return End::Lost { was_subscribed };
                }
                unanswered = true;
                let beat = message("phoenix", "heartbeat", json!({}), "heartbeat");
                if socket.send(frame(&beat)).await.is_err() {
                    return End::Lost { was_subscribed };
                }
                if std::mem::take(&mut personal_down)
                    && socket.send(frame(&join_personal(personal, token))).await.is_err()
                {
                    return End::Lost { was_subscribed };
                }
            }
            newer = tokens.recv() => {
                let Ok(newer) = newer else {
                    let _ = socket.close(None).await;
                    return End::Finished;
                };
                *token = newer;
                for topic in [TOPIC, personal] {
                    let update = message(topic, "access_token", json!({ "access_token": *token }), "token");
                    if socket.send(frame(&update)).await.is_err() {
                        return End::Lost { was_subscribed };
                    }
                }
            }
        }
    }
}

fn frame(value: &Value) -> Frame {
    Frame::text(value.to_string())
}

fn message(topic: &str, event: &str, payload: Value, reference: &str) -> Value {
    json!({ "topic": topic, "event": event, "payload": payload, "ref": reference })
}

fn join(token: &str) -> Value {
    let changes = json!([
        { "event": "INSERT", "schema": "public", "table": "messages" },
        { "event": "UPDATE", "schema": "public", "table": "messages" },
        { "event": "UPDATE", "schema": "public", "table": "user_sync" }
    ]);
    let payload = json!({
        "config": {
            "broadcast": { "ack": false, "self": false },
            "presence": { "key": "" },
            "postgres_changes": changes,
            "private": false
        },
        "access_token": token
    });
    message(TOPIC, "phx_join", payload, "join")
}

/// Joins the topic only this user may hear.
fn join_personal(topic: &str, token: &str) -> Value {
    let payload = json!({
        "config": {
            "broadcast": { "ack": false, "self": false },
            "presence": { "key": "" },
            "postgres_changes": [],
            "private": true
        },
        "access_token": token
    });
    message(topic, "phx_join", payload, "personal")
}

#[derive(Debug, PartialEq)]
enum Incoming {
    Subscribed,
    HeartbeatReply,
    Inserted(Row),
    /// A stored message whose text is encrypted: its id, and whether it is new.
    Sealed { id: String, new: bool },
    Updated(Row),
    Changed,
    Typing { conversation: String, user: String },
    Call(String),
    Snaps,
    /// The user's own topic is not being heard.
    PersonalDown,
    Failed(String),
    Other,
}

fn parse(text: &str, personal: &str) -> Incoming {
    let Ok(message) = serde_json::from_str::<Value>(text) else {
        return Incoming::Other;
    };
    let payload = &message["payload"];
    let ok = payload["status"] == "ok";
    if message["topic"] == personal {
        return parse_personal(&message, payload, ok);
    }
    match message["event"].as_str().unwrap_or_default() {
        "phx_reply" if message["ref"] == "heartbeat" => Incoming::HeartbeatReply,
        "phx_reply" if message["ref"] == "join" && !ok => {
            Incoming::Failed(format!("join refused: {}", payload["response"]))
        }
        // The database subscription is ready only when this says so, some
        // time after the join's reply.
        "system" if payload["extension"] == "postgres_changes" && ok => Incoming::Subscribed,
        "system" if payload["status"] == "error" => {
            Incoming::Failed(format!("subscription failed: {}", payload["message"]))
        }
        "postgres_changes" => {
            let data = &payload["data"];
            let row = || serde_json::from_value(data["record"].clone());
            // Nor does the row say who saw a picture that is seen once.
            let once = data["record"]["once"] == true && data["record"]["deleted_at"].is_null();
            let sealed = (data["record"]["sealed"].is_string() || once).then(|| data["record"]["id"].as_str()).flatten();
            match (data["table"].as_str(), data["type"].as_str()) {
                (Some("messages"), Some(change @ ("INSERT" | "UPDATE"))) if let Some(id) = sealed => {
                    Incoming::Sealed { id: id.to_owned(), new: change == "INSERT" }
                }
                (Some("messages"), Some("INSERT")) => row().map_or(Incoming::Other, Incoming::Inserted),
                (Some("messages"), Some("UPDATE")) => row().map_or(Incoming::Other, Incoming::Updated),
                (Some("user_sync"), _) => Incoming::Changed,
                _ => Incoming::Other,
            }
        }
        "phx_error" | "phx_close" if message["topic"] == TOPIC => {
            Incoming::Failed("channel closed".to_owned())
        }
        _ => Incoming::Other,
    }
}

fn parse_personal(message: &Value, payload: &Value, ok: bool) -> Incoming {
    match message["event"].as_str().unwrap_or_default() {
        "broadcast" if payload["event"] == "typing" => {
            let told = &payload["payload"];
            match (told["conversation_id"].as_str(), told["user_id"].as_str()) {
                (Some(conversation), Some(user)) => {
                    Incoming::Typing { conversation: conversation.to_owned(), user: user.to_owned() }
                }
                _ => Incoming::Other,
            }
        }
        "broadcast" if payload["event"] == "call" => payload["payload"]["call_id"]
            .as_str()
            .map_or(Incoming::Other, |id| Incoming::Call(id.to_owned())),
        "broadcast" if payload["event"] == "snap" => Incoming::Snaps,
        "phx_reply" if message["ref"] == "personal" && !ok => {
            log::warn!("realtime: own topic refused: {}", payload["response"]);
            Incoming::PersonalDown
        }
        "phx_error" | "phx_close" => Incoming::PersonalDown,
        _ => Incoming::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Incoming {
        super::parse(text, "realtime:user:me")
    }

    #[test]
    fn the_own_topic_tells_who_is_typing_and_fails_alone() {
        let typing = r#"{"topic":"realtime:user:me","event":"broadcast","ref":null,"payload":{"event":"typing","type":"broadcast","payload":{"id":"x","conversation_id":"c1","user_id":"u2"}}}"#;
        assert_eq!(parse(typing), Incoming::Typing { conversation: "c1".to_owned(), user: "u2".to_owned() });
        assert_eq!(parse(&typing.replace("user:me", "user:you")), Incoming::Other);
        let call = r#"{"topic":"realtime:user:me","event":"broadcast","ref":null,"payload":{"event":"call","type":"broadcast","payload":{"id":"x","call_id":"k1"}}}"#;
        assert_eq!(parse(call), Incoming::Call("k1".to_owned()));
        let refused = r#"{"topic":"realtime:user:me","event":"phx_reply","ref":"personal","payload":{"status":"error","response":{}}}"#;
        assert_eq!(parse(refused), Incoming::PersonalDown);
    }

    #[test]
    fn a_join_reply_alone_is_not_a_subscription() {
        let reply = r#"{"topic":"realtime:chatwave","event":"phx_reply","ref":"join","payload":{"status":"ok","response":{}}}"#;
        assert_eq!(parse(reply), Incoming::Other);
        let system = r#"{"topic":"realtime:chatwave","event":"system","ref":null,"payload":{"status":"ok","extension":"postgres_changes","message":"Subscribed to PostgreSQL"}}"#;
        assert_eq!(parse(system), Incoming::Subscribed);
    }

    #[test]
    fn a_refused_join_fails() {
        let reply = r#"{"topic":"realtime:chatwave","event":"phx_reply","ref":"join","payload":{"status":"error","response":{"reason":"expired"}}}"#;
        assert!(matches!(parse(reply), Incoming::Failed(_)));
    }

    #[test]
    fn an_insert_gives_its_row() {
        let insert = r#"{"topic":"realtime:chatwave","event":"postgres_changes","ref":null,"payload":{"ids":[1],"data":{"type":"INSERT","schema":"public","table":"messages","record":{"id":"m1","seq":7,"conversation_id":"c1","sender_id":"u2","body":"Chào","created_at":"2026-12-28T10:00:00+00:00"}}}}"#;
        let Incoming::Inserted(row) = parse(insert) else {
            panic!("not an insert");
        };
        assert_eq!((row.seq, row.body.as_str()), (7, "Chào"));
    }

    #[test]
    fn an_encrypted_row_gives_its_id_only() {
        let row = |change: &str, sealed: &str| {
            parse(&format!(r#"{{"topic":"realtime:chatwave","event":"postgres_changes","ref":null,"payload":{{"data":{{"type":"{change}","table":"messages","record":{{"id":"m1","seq":7,"conversation_id":"c1","sender_id":"u2","body":"","sealed":{sealed},"created_at":"2026-12-28T10:00:00+00:00"}}}}}}}}"#))
        };
        assert_eq!(row("INSERT", r#""\\xc30d""#), Incoming::Sealed { id: "m1".to_owned(), new: true });
        assert_eq!(row("UPDATE", r#""\\xc30d""#), Incoming::Sealed { id: "m1".to_owned(), new: false });
        // Taken back, or a file without words: all of it is there.
        assert!(matches!(row("UPDATE", "null"), Incoming::Updated(_)));
        // Whether a picture that is seen once was seen is not in the row.
        assert_eq!(row("UPDATE", r#"null,"once":true"#), Incoming::Sealed { id: "m1".to_owned(), new: false });
        assert!(matches!(row("UPDATE", r#"null,"once":true,"deleted_at":"2026-12-28T10:01:00+00:00""#), Incoming::Updated(_)));
    }

    #[test]
    fn a_sync_row_means_something_changed() {
        let update = r#"{"topic":"realtime:chatwave","event":"postgres_changes","ref":null,"payload":{"data":{"type":"UPDATE","table":"user_sync","record":{"user_id":"me","version":4}}}}"#;
        assert_eq!(parse(update), Incoming::Changed);
    }

    #[test]
    fn garbage_is_ignored() {
        assert_eq!(parse("nope"), Incoming::Other);
        assert_eq!(parse("{}"), Incoming::Other);
    }
}
