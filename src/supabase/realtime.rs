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
    /// A message was taken back.
    Updated(Row),
    /// Friends, conversations or members changed.
    Changed,
    /// The connection is gone; another attempt follows.
    Lost,
}

/// Starts listening. Each token received replaces the last, also on an open
/// connection; closing `tokens` or dropping the event receiver ends it.
pub(crate) fn start(tokens: Receiver<String>, events: Sender<Event>) {
    let run = move || {
        // Two crypto providers may be linked: name one. An error means that
        // one was installed already, which serves as well. rustls deprecates
        // ring for lacking post-quantum key exchange; its successor needs a C
        // toolchain for every phone target.
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(runtime) => runtime.block_on(run(tokens, events)),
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

async fn run(tokens: Receiver<String>, events: Sender<Event>) {
    let Ok(mut token) = tokens.recv().await else {
        return;
    };
    let mut attempt = 0_u32;
    loop {
        while let Ok(newer) = tokens.try_recv() {
            token = newer;
        }
        match listen(&mut token, &tokens, &events).await {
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

async fn listen(token: &mut String, tokens: &Receiver<String>, events: &Sender<Event>) -> End {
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
    if socket.send(frame(&join(token))).await.is_err() {
        return End::Lost { was_subscribed };
    }

    let mut heartbeat = interval(HEARTBEAT);
    heartbeat.set_missed_tick_behavior(MissedTickBehavior::Delay);
    heartbeat.tick().await; // The first tick is immediate.
    let mut unanswered = false;
    loop {
        tokio::select! {
            incoming = socket.next() => {
                let text = match incoming {
                    Some(Ok(Frame::Text(text))) => text,
                    Some(Ok(Frame::Close(_)) | Err(_)) | None => return End::Lost { was_subscribed },
                    Some(Ok(_)) => continue,
                };
                let event = match parse(text.as_str()) {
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
                    Incoming::Changed => Event::Changed,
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
            }
            newer = tokens.recv() => {
                let Ok(newer) = newer else {
                    let _ = socket.close(None).await;
                    return End::Finished;
                };
                *token = newer;
                let update = message(TOPIC, "access_token", json!({ "access_token": *token }), "token");
                if socket.send(frame(&update)).await.is_err() {
                    return End::Lost { was_subscribed };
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

#[derive(Debug, PartialEq)]
enum Incoming {
    Subscribed,
    HeartbeatReply,
    Inserted(Row),
    Updated(Row),
    Changed,
    Failed(String),
    Other,
}

fn parse(text: &str) -> Incoming {
    let Ok(message) = serde_json::from_str::<Value>(text) else {
        return Incoming::Other;
    };
    let payload = &message["payload"];
    let ok = payload["status"] == "ok";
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
            match (data["table"].as_str(), data["type"].as_str()) {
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

#[cfg(test)]
mod tests {
    use super::*;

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
