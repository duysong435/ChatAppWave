//! What shows during a call, over all pages.

use std::{pin::pin, time::Duration};

use futures_util::future::select;
use nsh_base::button;
use nsh_core::{element::ElementRef, prelude::*, time::unix_ms};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Call, Phase, close, end, ring::Ring, set_phase, state};
use crate::{
    config, session,
    supabase::{ApiError, db},
    ui,
};

const PAGE: &str = include_str!("page.html");
/// The page's origin: `https`, or it gets no microphone. Nothing is there.
const ORIGIN: &str = "https://call.chatwave.invalid/";
/// How long two devices look for each other.
const CONNECTING_MS: f64 = 40_000.0;
const DARK: u32 = 0x000b_1f1d;
const RED: u32 = 0x00dc_2626;
const GREEN: u32 = 0x0016_a34a;

/// What the page says ([`PAGE`] documents it).
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Said {
    Ready,
    Signal { kind: String, data: String },
    State { value: String },
    Error { name: String },
}

pub(crate) fn screen() -> impl IntoElement {
    let id = computed(|| super::current().map(|call| call.id));
    dynamic(move || match id.get().and_then(|_| untracked(super::current)) {
        Some(call) => overlay().absolute().inset_0().child(calling(call)).into_element(),
        None => view().into_element(),
    })
}

fn calling(call: Call) -> impl IntoElement {
    let Call { id, name, peer, video, mine, .. } = call;
    let id = SharedString::from(id);
    let page = element_ref();
    let (page_says, said) = async_channel::unbounded::<Said>();
    let (nudge, nudged) = async_channel::unbounded::<()>();
    state().update(|state| state.nudge = Some(nudge));
    let phase = computed(|| super::current().map(|call| call.phase));
    // The page is there once the media may start: the call exists, or was
    // answered.
    let open = signal(false);
    let busy = signal(false);
    let (mic, camera) = (signal(true), signal(true));

    let ready = signal(false);

    let finish = {
        let id = id.clone();
        move |why: &'static str| {
            let id = id.clone();
            // The page goes, and with it the microphone and the camera.
            let _ = open.try_set(false);
            set_phase(&id, Phase::Over(why));
            spawn(async move {
                timer(Duration::from_millis(1800)).await;
                close(&id);
            });
        }
    };

    // The server: is the call still on, and what does the other side say.
    {
        let (id, finish) = (id.clone(), finish.clone());
        spawn(async move {
            if mine {
                let conversation = untracked(super::current).map(|call| call.conversation).unwrap_or_default();
                let made = async {
                    db::start_call(&session::token().await?, &id, &conversation, video).await
                };
                if let Err(error) = made.await {
                    finish(error.message());
                    return;
                }
                open.set(true);
            }
            follow(&id, page, (ready, busy), nudged, finish).await;
        });
    }
    // The page: its signals go in order, one by one.
    {
        let (id, finish) = (id.clone(), finish.clone());
        spawn(async move {
            while let Ok(said) = said.recv().await {
                hear(&id, (mine, video), page, ready, said, &finish).await;
            }
        });
    }
    // Rings until answered.
    effect(move || {
        let there = match phase.get() {
            Some(Phase::Incoming) => false,
            Some(Phase::Calling) => true,
            _ => return,
        };
        spawn(async move {
            let _ring = Ring::start(there);
            std::future::pending::<()>().await;
        });
    });

    let hang_up = {
        let id = id.clone();
        move || {
            end(&id);
            close(&id);
        }
    };
    let answer = {
        let (id, finish) = (id.clone(), finish.clone());
        move || {
            if busy.get_untracked() {
                return;
            }
            busy.set(true);
            let (id, finish) = (id.clone(), finish.clone());
            spawn(async move {
                match async { db::answer_call(&session::token().await?, &id).await }.await {
                    Ok(()) => {
                        set_phase(&id, Phase::Connecting);
                        open.set(true);
                    }
                    Err(ApiError::Refused { .. }) => finish("Cuộc gọi đã kết thúc."),
                    Err(error) => finish(error.message()),
                }
            });
        }
    };

    let initial = name.clone();
    view()
        .flex_1()
        .bg(rgb(DARK))
        .p_safe_area()
        .child(
            view()
                .items_center()
                .gap_2()
                .pt_6()
                .pb_3()
                .child(ui::avatar(move || initial.clone(), move || peer.clone()))
                .child(light(name).text_size(px(24.0)).font_weight(FontWeight::SEMIBOLD))
                .child(status(phase, video)),
        )
        .child(view().flex_1().child(when(open, move || {
            let says = page_says.clone();
            web_view_html(PAGE, Some(ORIGIN))
                .element_ref(&page)
                .flex_1()
                .on_message(move |text: &str| match serde_json::from_str(text) {
                    Ok(said) => drop(says.try_send(said)),
                    Err(_) => log::warn!("call: the page said something odd"),
                })
        })))
        .child(
            when(
                move || phase.get() == Some(Phase::Incoming),
                {
                    let hang_up = hang_up.clone();
                    move || {
                        buttons()
                            .child(round("✕", "Từ chối", || RED, hang_up.clone()))
                            .child(round("📞", "Nghe", || GREEN, answer.clone()))
                    }
                },
            )
            .otherwise(move || {
                let toggle = move |signal: Signal<bool>, name: &'static str| {
                    move || {
                        signal.update(|on| *on = !*on);
                        page.post_message(json!({ name: signal.get_untracked() }).to_string());
                    }
                };
                let shade = |on: Signal<bool>| move || if on.get() { 0x0033_4f4c } else { 0x009a_a5a4 };
                buttons()
                    .child(round("🎤", "Micro", shade(mic), toggle(mic, "mic")))
                    .child(video.then(|| round("🎥", "Camera", shade(camera), toggle(camera, "camera"))))
                    .child(video.then(|| {
                        round("🔄", "Đổi camera", || 0x0033_4f4c, move || {
                            page.post_message(json!({ "flip": true }).to_string());
                        })
                    }))
                    .child(round("✕", "Kết thúc", || RED, hang_up.clone()))
            }),
        )
}

/// Asks the server about the call until it is over: at once when told, and
/// now and then in case a word was lost.
async fn follow(
    id: &str,
    page: ElementRef,
    (ready, answering): (Signal<bool>, Signal<bool>),
    nudged: async_channel::Receiver<()>,
    finish: impl Fn(&'static str),
) {
    let mut after = 0;
    let mut connecting_since = None;
    let now = || untracked(super::current).filter(|call| call.id == id).map(|call| call.phase);
    loop {
        let phase = now();
        let wait = match phase {
            None | Some(Phase::Over(_)) => return,
            Some(Phase::Connected(_)) => 10,
            _ => 2,
        };
        if phase == Some(Phase::Connecting) {
            if unix_ms() - *connecting_since.get_or_insert_with(unix_ms) > CONNECTING_MS {
                end(id);
                finish("Không kết nối được hai máy.");
                return;
            }
        } else {
            connecting_since = None;
        }
        // Signals wait on the server until the page can take them.
        let from = if ready.get_untracked() { after } else { i64::MAX };
        let answer = async { db::follow_call(&session::token().await?, id, from).await };
        let answer = answer.await;
        // The user may have answered meanwhile, or hung up.
        let phase = now();
        match answer {
            _ if matches!(phase, None | Some(Phase::Over(_))) => return,
            Ok(call) if call.state == "ended" => {
                // It may have rung out: the server is told, for the missed call.
                end(id);
                finish(if phase == Some(Phase::Calling) { "Không trả lời." } else { "Cuộc gọi đã kết thúc." });
                return;
            }
            Ok(call) => {
                if call.state == "accepted" {
                    match phase {
                        Some(Phase::Calling) => set_phase(id, Phase::Connecting),
                        // Another device of the user's has it.
                        Some(Phase::Incoming) if !answering.get_untracked() => {
                            finish("Đã nghe trên máy khác.");
                            return;
                        }
                        _ => {}
                    }
                }
                for signal in call.signals {
                    after = signal.id;
                    page.post_message(json!({ "signal": { "kind": signal.kind, "data": signal.data } }).to_string());
                }
            }
            Err(error) => log::warn!("call: {error:?}"),
        }
        let _ = select(pin!(timer(Duration::from_secs(wait))), pin!(nudged.recv())).await;
        while nudged.try_recv().is_ok() {}
    }
}

/// Does what the page asks.
async fn hear(
    id: &str,
    (mine, video): (bool, bool),
    page: ElementRef,
    ready: Signal<bool>,
    said: Said,
    finish: &impl Fn(&'static str),
) {
    match said {
        Said::Ready => {
            let start = json!({ "start": { "caller": mine, "video": video, "ice": ice() } });
            page.post_message(start.to_string());
            ready.set(true);
            super::told(id);
        }
        Said::Signal { kind, data } => {
            for _ in 0..5 {
                let sent = async {
                    db::send_call_signal(&session::token().await?, id, &kind, &data).await
                };
                match sent.await {
                    Err(error) if error.is_temporary() => timer(Duration::from_secs(1)).await,
                    _ => break,
                }
            }
        }
        Said::State { value } => {
            let phase = untracked(super::current).map(|call| call.phase);
            match (value.as_str(), phase) {
                (_, None | Some(Phase::Over(_))) => {}
                ("connected", Some(Phase::Connected(_))) => {}
                ("connected", _) => set_phase(id, Phase::Connected(unix_ms())),
                // It looks for a new way by itself; not for ever.
                ("failed", _) => set_phase(id, Phase::Connecting),
                _ => {}
            }
        }
        Said::Error { name } => {
            log::warn!("call: no media: {name}");
            end(id);
            finish(if name == "NotAllowedError" {
                "Cần quyền micro và camera. Bật trong Cài đặt của máy."
            } else {
                "Không mở được micro hoặc camera."
            });
        }
    }
}

/// The servers that help two devices find each other; the second, if the app
/// was built with one, also carries the media where they cannot.
fn ice() -> Value {
    let mut servers = vec![json!({ "urls": config::STUN_URL })];
    if !config::TURN_URL.is_empty() {
        servers.push(json!({
            "urls": config::TURN_URL.split(',').map(str::trim).collect::<Vec<_>>(),
            "username": config::TURN_USERNAME,
            "credential": config::TURN_PASSWORD,
        }));
    }
    Value::Array(servers)
}

fn light(label: impl IntoReactive<SharedString>) -> Text {
    text(label).number_of_lines(1).text_color(rgb(0x00ff_ffff))
}

fn status(phase: Memo<Option<Phase>>, video: bool) -> impl IntoElement {
    let now = signal(unix_ms());
    effect(move || {
        if matches!(phase.get(), Some(Phase::Connected(_))) {
            spawn(async move {
                loop {
                    now.set(unix_ms());
                    timer(Duration::from_secs(1)).await;
                }
            });
        }
    });
    light(move || match phase.get() {
        Some(Phase::Incoming) if video => "Gọi video cho bạn".to_owned(),
        Some(Phase::Incoming) => "Gọi cho bạn".to_owned(),
        Some(Phase::Calling) => "Đang gọi…".to_owned(),
        Some(Phase::Connecting) => "Đang kết nối…".to_owned(),
        Some(Phase::Connected(since)) => ui::clock((now.get() - since) / 1000.0),
        Some(Phase::Over(why)) => why.to_owned(),
        None => String::new(),
    })
    .text_size(px(16.0))
    .opacity(0.8)
}

fn buttons() -> View {
    view().flex_row().justify_center().gap_4().py_6()
}

fn round(
    sign: &'static str,
    label: &'static str,
    shade: impl Fn() -> u32 + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .on_press(on_press)
        .items_center()
        .gap_1()
        .active(|s| s.opacity(0.6))
        .child(
            view()
                .size(px(60.0))
                .rounded(px(30.0))
                .items_center()
                .justify_center()
                .bg(move || rgb(shade()))
                .child(light(sign).text_size(px(24.0))),
        )
        .child(light(label).text_xs())
}
