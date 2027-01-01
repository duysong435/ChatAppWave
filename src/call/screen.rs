//! What shows during a call, over all pages.

use std::{pin::pin, time::Duration};

use async_channel::Sender;
use futures_util::future::select;
use nsh_base::button;
use nsh_core::{element::ElementRef, platform::Lifecycle, prelude::*, time::unix_ms};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Call, End, Phase, answered_outside, close, end, group, ring::{Ring, Sound}, set_phase, state, system};
use crate::{
    config, icons,
    permit::{self, Need},
    session,
    supabase::{ApiError, db},
    ui,
};

const PAGE: &str = include_str!("page.html");

/// [`PAGE`] in the language that shows.
fn in_words() -> String {
    PAGE.replace("Camera đang tắt", tr!("Camera đang tắt")).replace("đang kết nối…", tr!("đang kết nối…"))
}

/// The page's origin: `https`, or it gets no microphone. Nothing is there.
pub(crate) const ORIGIN: &str = "https://call.chatwave.invalid/";
/// How long two devices look for each other.
const CONNECTING_MS: f64 = 40_000.0;
const DARK: u32 = 0x000b_1f1d;
const RED: u32 = 0x00dc_2626;
const GREEN: u32 = 0x0016_a34a;

/// What the page says ([`PAGE`] documents it).
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub(super) enum Said {
    Ready,
    Signal { seat: i64, kind: String, data: String },
    State { value: String },
    Error { name: String },
}

pub(crate) fn screen() -> impl IntoElement {
    let id = computed(|| super::current().map(|call| call.id));
    dynamic(move || match id.get().and_then(|_| untracked(super::current)) {
        Some(call) => {
            let shown = overlay().absolute().inset_0();
            if call.group.is_some() {
                shown.child(group::calling(call)).into_element()
            } else {
                shown.child(calling(call)).into_element()
            }
        }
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
    // The page is there once the media may start: the call exists, or the user
    // answers.
    let open = signal(false);
    let busy = signal(false);

    let ready = signal(false);
    // Whether the call reached a device of the other person.
    let rings = signal(false);
    let carriers = signal(None);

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
                if let Err(error) = place(&id, conversation, video).await {
                    finish(error.message());
                    return;
                }
                open.set(true);
            }
            {
                // While it rings, so that nobody waits for it afterwards.
                let id = id.clone();
                spawn(async move { find_carriers(carriers, Some(&id), None).await });
            }
            follow((&id, mine), page, (ready, busy, rings), nudged, finish).await;
        });
    }
    // The page: its signals go in order, one by one.
    {
        let (id, finish) = (id.clone(), finish.clone());
        spawn(async move {
            while let Ok(said) = said.recv().await {
                hear(&id, (mine, video), page, (ready, carriers), said, &finish).await;
            }
        });
    }
    ring(move || match phase.get() {
        Some(Phase::Incoming) => Some(Sound::Here),
        Some(Phase::Calling) => Some(Sound::calling(rings.get())),
        _ => None,
    });

    let hang_up = {
        let id = id.clone();
        move || {
            end(End::Call(id.to_string()));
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
            // The camera takes its time, and so does the server.
            open.set(true);
            let (id, finish) = (id.clone(), finish.clone());
            spawn(async move {
                match async { db::answer_call(&session::token().await?, &id).await }.await {
                    Ok(()) => set_phase(&id, Phase::Connecting),
                    Err(ApiError::Refused { .. }) => finish(tr!("Cuộc gọi đã kết thúc.")),
                    Err(error) => finish(error.message()),
                }
            });
        }
    };

    let initial = name.clone();
    layout(
        ui::avatar(move || initial.clone(), move || peer.clone()),
        name,
        status(phase, rings, video),
        Parts { page, says: page_says, open: open.into_reactive(), video, loud: video },
        move || phase.get() == Some(Phase::Incoming),
        answer,
        hang_up,
    )
}

/// Rings the other person. Goes on when the user hangs up meanwhile, and then
/// ends the call: what `hang_up` said may have come before it was there.
async fn place(id: &str, conversation: String, video: bool) -> Result<(), ApiError> {
    let (done, made) = async_channel::bounded(1);
    let id = id.to_owned();
    super::outlive(async move {
        let result =
            async { db::start_call(&session::token().await?, &id, &conversation, video).await }.await;
        let here = untracked(super::current).is_some_and(|call| call.id == id);
        // Without an answer it may be there too.
        if !here || result.as_ref().is_err_and(ApiError::is_temporary) {
            end(End::Call(id));
        }
        let _ = done.try_send(result);
    });
    made.recv().await.unwrap_or(Err(ApiError::Network))
}

/// Rings while `which` says so, with that sound. While the app is not in front,
/// Android rings for a call that comes (`Ringing.java`); once answered there, it
/// does not ring again here.
pub(super) fn ring(which: impl Fn() -> Option<Sound> + 'static) {
    let system = || cfg!(target_os = "android") && lifecycle() == Lifecycle::Background;
    let which = computed(move || which().filter(|sound| *sound != Sound::Here || !(system() || answered_outside())));
    effect(move || {
        if let Some(sound) = which.get() {
            spawn(async move {
                let conversation = untracked(super::current).map(|call| call.conversation);
                let _ring = Ring::start(sound, conversation.as_deref());
                std::future::pending::<()>().await;
            });
        }
    });
}

/// The page of a call, and what it needs.
pub(super) struct Parts {
    pub(super) page: ElementRef,
    pub(super) says: Sender<Said>,
    /// Whether the page is there, and with it the microphone and the camera.
    pub(super) open: Reactive<bool>,
    pub(super) video: bool,
    /// Whether it begins on the loudspeaker, not at the ear.
    pub(super) loud: bool,
}

/// Who it is with, the page, and the buttons.
pub(super) fn layout(
    avatar: impl IntoElement,
    name: String,
    status: impl IntoElement,
    Parts { page, says, open, video, loud }: Parts,
    rings: impl Fn() -> bool + 'static,
    answer: impl Fn() + Clone + 'static,
    hang_up: impl Fn() + Clone + 'static,
) -> impl IntoElement {
    let (mic, camera) = (signal(true), signal(true));
    let (speaker, chosen) = (signal(loud), signal(false));
    let route = move || async move {
        // Later than the end of the call, it would leave the phone as in a call.
        if untracked(super::current).is_none() {
            return;
        }
        let now = system::route(speaker.get_untracked(), !chosen.get_untracked()).await;
        let _ = speaker.try_set(now);
    };
    {
        // What answering starts is the screen's, not this effect's.
        let (owner, answer) = (Owner::current(), answer.clone());
        let answered = computed(answered_outside);
        effect(move || {
            if answered.get() {
                owner.run(|| untracked(&answer));
            }
        });
    }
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
                .child(avatar)
                .child(light(name).text_size(px(24.0)).font_weight(FontWeight::SEMIBOLD))
                .child(status),
        )
        .child(view().flex_1().child(when(open, move || {
            let says = says.clone();
            let need = if video { Need::CameraAndMicrophone } else { Need::Microphone };
            permit::asking(need);
            web_view_html(in_words(), Some(ORIGIN))
                .element_ref(&page)
                .flex_1()
                .on_message(move |text: &str| match serde_json::from_str(text) {
                    Ok(said) => {
                        // The user may have pressed before the page was there.
                        if matches!(said, Said::Ready) {
                            let on = json!({ "mic": mic.get_untracked(), "camera": camera.get_untracked() });
                            page.post_message(on.to_string());
                        }
                        if matches!(&said, Said::Error { name } if name == "NotAllowedError") {
                            permit::refused(need);
                        }
                        if matches!(&said, Said::State { value } if value == "connected") {
                            spawn(async move {
                                route().await;
                                // The web view chooses for itself as its sound begins.
                                timer(Duration::from_secs(1)).await;
                                route().await;
                            });
                        }
                        drop(says.try_send(said));
                    }
                    Err(_) => log::warn!("call: the page said something odd"),
                })
        })))
        .child(
            when(
                rings,
                {
                    let hang_up = hang_up.clone();
                    move || {
                        buttons()
                            .child(round(|| icons::PHONE_DISCONNECT_FILL, tr!("Từ chối"), || RED, hang_up.clone()))
                            .child(round(|| icons::PHONE_FILL, tr!("Nghe"), || GREEN, answer.clone()))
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
                    .child(round(on_off(mic, icons::MICROPHONE_FILL, icons::MICROPHONE_SLASH_FILL), "Micro", shade(mic), toggle(mic, "mic")))
                    .child(video.then(|| round(on_off(camera, icons::VIDEO_CAMERA_FILL, icons::VIDEO_CAMERA_SLASH_FILL), "Camera", shade(camera), toggle(camera, "camera"))))
                    .child(video.then(|| {
                        round(|| icons::CAMERA_ROTATE_FILL, tr!("Đổi camera"), || 0x0033_4f4c, move || {
                            page.post_message(json!({ "flip": true }).to_string());
                        })
                    }))
                    .child(system::HAS_SPEAKER.then(|| {
                        let lit = move || if speaker.get() { 0x009a_a5a4 } else { 0x0033_4f4c };
                        round(|| icons::SPEAKER_HIGH_FILL, tr!("Loa ngoài"), lit, move || {
                            chosen.set(true);
                            speaker.update(|on| *on = !*on);
                            spawn(route());
                        })
                    }))
                    .child(round(|| icons::PHONE_DISCONNECT_FILL, tr!("Kết thúc"), || RED, hang_up.clone()))
            }),
        )
}

/// Asks the server about the call until it is over: at once when told, and
/// now and then in case a word was lost.
async fn follow(
    (id, mine): (&str, bool),
    page: ElementRef,
    (ready, answering, rings): (Signal<bool>, Signal<bool>, Signal<bool>),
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
                end(End::Call(id.to_owned()));
                finish(tr!("Không kết nối được hai máy."));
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
                end(End::Call(id.to_owned()));
                finish(if phase == Some(Phase::Calling) { tr!("Không trả lời.") } else { tr!("Cuộc gọi đã kết thúc.") });
                return;
            }
            Ok(call) => {
                rings.set(call.rings);
                if call.state == "accepted" {
                    match phase {
                        Some(Phase::Calling) => set_phase(id, Phase::Connecting),
                        // Another device of the user's has it.
                        Some(Phase::Incoming) if !answering.get_untracked() => {
                            finish(tr!("Đã nghe trên máy khác."));
                            return;
                        }
                        _ => {}
                    }
                }
                for signal in call.signals {
                    after = signal.id;
                    let signal = json!({ "seat": seats(mine).1, "kind": signal.kind, "data": signal.data });
                    page.post_message(json!({ "signal": signal }).to_string());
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
    (ready, carriers): (Signal<bool>, Signal<Option<Vec<Value>>>),
    said: Said,
    finish: &impl Fn(&'static str),
) {
    match said {
        Said::Ready => {
            let (me, other) = seats(mine);
            page.post_message(json!({ "start": { "me": me, "video": video, "group": false } }).to_string());
            page.post_message(json!({ "ice": ice(carriers).await }).to_string());
            page.post_message(json!({ "people": [{ "seat": other, "name": "" }] }).to_string());
            ready.set(true);
            super::told(id);
        }
        Said::Signal { kind, data, .. } => {
            // Another device of the user's may have answered first: until the
            // server says which, the other side hears nothing from here.
            while untracked(super::current).is_some_and(|call| call.id == id && call.phase == Phase::Incoming) {
                timer(Duration::from_millis(20)).await;
            }
            if !untracked(super::current).is_some_and(|call| call.id == id && !matches!(call.phase, Phase::Over(_))) {
                return;
            }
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
            // What the other side says to mend it is not to wait for the next
            // round: with the network, Realtime may be gone too.
            if value != "connected" {
                super::told(id);
            }
        }
        Said::Error { name } => {
            log::warn!("call: no media: {name}");
            end(End::Call(id.to_owned()));
            finish(no_media(&name));
        }
    }
}

/// The user's number in the page of a call between two, and the other's. The
/// one who called has the higher, and so makes the offers.
fn seats(mine: bool) -> (i64, i64) {
    if mine { (1, 0) } else { (0, 1) }
}

pub(super) fn no_media(error: &str) -> &'static str {
    if error == "NotAllowedError" {
        tr!("Cần quyền micro và camera. Bật trong Cài đặt của máy.")
    } else {
        tr!("Không mở được micro hoặc camera.")
    }
}

/// Finds the servers that carry the media of this call where its devices cannot
/// reach each other: those the app was built with, or those the server lets it use.
pub(super) async fn find_carriers(carriers: Signal<Option<Vec<Value>>>, call: Option<&str>, seat: Option<i64>) {
    let found = if config::TURN_URL.is_empty() {
        let found = async { db::turn_servers(&session::token().await?, call, seat).await };
        found.await.unwrap_or_else(|error: ApiError| {
            log::warn!("call: nothing carries it: {error:?}");
            Vec::new()
        })
    } else {
        vec![json!({
            "urls": config::TURN_URL.split(',').map(str::trim).collect::<Vec<_>>(),
            "username": config::TURN_USERNAME,
            "credential": config::TURN_PASSWORD,
        })]
    };
    let _ = carriers.try_set(Some(found));
}

/// The servers that help two devices find each other, and those that
/// [`find_carriers`] found. Most calls do without: it is not waited for long.
pub(super) async fn ice(carriers: Signal<Option<Vec<Value>>>) -> Value {
    for _ in 0..250 {
        if carriers.with_untracked(Option::is_some) {
            break;
        }
        timer(Duration::from_millis(20)).await;
    }
    let mut servers = vec![json!({ "urls": config::STUN_URL })];
    servers.extend(carriers.get_untracked().unwrap_or_default());
    Value::Array(servers)
}

pub(super) fn light(label: impl IntoReactive<SharedString>) -> Text {
    text(label).number_of_lines(1).text_color(rgb(0x00ff_ffff))
}

/// The time, by the second while a call is on.
pub(super) fn ticking(phase: Memo<Option<Phase>>) -> Signal<f64> {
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
    now
}

fn status(phase: Memo<Option<Phase>>, rings: Signal<bool>, video: bool) -> impl IntoElement {
    let now = ticking(phase);
    light(move || match phase.get() {
        Some(Phase::Incoming) if video => tr!("Gọi video cho bạn").to_owned(),
        Some(Phase::Incoming) => tr!("Gọi cho bạn").to_owned(),
        Some(Phase::Calling) if rings.get() => tr!("Đang đổ chuông…").to_owned(),
        Some(Phase::Calling) => tr!("Đang gọi…").to_owned(),
        Some(Phase::Connecting) => tr!("Đang kết nối…").to_owned(),
        Some(Phase::Connected(since)) => ui::clock((now.get() - since) / 1000.0),
        Some(Phase::Over(why)) => why.to_owned(),
        None => String::new(),
    })
    .text_size(px(16.0))
    .opacity(0.8)
}

fn buttons() -> View {
    view().flex_row().justify_center().gap_1().px_2().py_6()
}

fn on_off(on: Signal<bool>, yes: &'static str, no: &'static str) -> impl Fn() -> &'static str {
    move || if on.get() { yes } else { no }
}

fn round(
    icon: impl Fn() -> &'static str + 'static,
    label: &'static str,
    shade: impl Fn() -> u32 + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .on_press(on_press)
        // Five of them fit on a narrow screen.
        .flex_1()
        .max_w(px(76.0))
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
                .child(ui::changing_icon(icon, 28.0).text_color(rgb(0x00ff_ffff))),
        )
        .child(light(label).text_xs())
}
