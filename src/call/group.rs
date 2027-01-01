//! The screen of a call in a group. Every device talks to every other: the
//! server says who is there, and carries what they say to find each other.

use std::{pin::pin, time::Duration};

use futures_util::future::select;
use nsh_core::{element::ElementRef, prelude::*, time::unix_ms};
use serde_json::{Value, json};

use super::{
    Call, End, Group, Phase, close, end, enter, over,
    screen::{Parts, Said, find_carriers, ice, layout, light, no_media, ring, ticking},
    ring::Sound,
    set_phase, state,
};
use crate::{
    chat, session,
    supabase::{ApiError, db},
    ui,
};

/// How long somebody waits in a call for others.
const ALONE_MS: f64 = 60_000.0;

pub(super) fn calling(call: Call) -> impl IntoElement {
    let Call { id, conversation, name, video, mine, group, .. } = call;
    let starter = group.map(|Group { starter, .. }| starter).unwrap_or_default();
    let id = SharedString::from(id);
    let page = element_ref();
    let (says, said) = async_channel::unbounded::<Said>();
    let (nudge, nudged) = async_channel::unbounded::<()>();
    state().update(|state| state.nudge = Some(nudge));
    let phase = computed(|| super::current().map(|call| call.phase));
    let seat = computed(|| super::current().and_then(|call| call.group).and_then(|group| group.seat));
    let ready = signal(false);
    // How many others there are.
    let others = signal(0_usize);
    let met = signal(false);
    // Whether the call reached a device of anybody.
    let rings = signal(false);
    let carriers = signal(None);

    {
        let id = id.clone();
        effect(move || {
            if let Some(seat) = seat.get() {
                spawn(find_carriers(carriers, None, Some(seat)));
                let (id, nudged) = (id.clone(), nudged.clone());
                spawn(async move { follow(&id, seat, page, ready, (others, met, rings), nudged).await });
            }
        });
    }
    // The page: its signals go in order, one by one.
    {
        let id = id.clone();
        spawn(async move {
            while let Ok(said) = said.recv().await {
                if let Some(seat) = seat.get_untracked() {
                    hear(&id, (seat, video), page, (ready, carriers), said).await;
                }
            }
        });
    }
    // Nothing need say that it stopped ringing: the app asks.
    {
        let id = id.clone();
        let incoming = computed(move || phase.get() == Some(Phase::Incoming));
        effect(move || {
            if incoming.get() {
                let id = id.clone();
                spawn(async move {
                    for _ in 0..14 {
                        timer(Duration::from_secs(5)).await;
                        super::check();
                    }
                    close(&id);
                });
            }
        });
    }
    ring(move || match phase.get() {
        Some(Phase::Incoming) => Some(Sound::Here),
        Some(Phase::Calling) if mine && !met.get() => Some(Sound::calling(rings.get())),
        _ => None,
    });

    let hang_up = {
        let id = id.clone();
        move || {
            match (phase.get_untracked(), seat.get_untracked()) {
                (Some(Phase::Incoming), _) => end(End::Decline(id.to_string())),
                (_, Some(seat)) => end(End::Seat(seat)),
                // `enter` gives back a seat that comes later.
                _ => {}
            }
            close(&id);
        }
    };
    let answer = {
        let id = id.clone();
        move || {
            if phase.get_untracked() == Some(Phase::Incoming) {
                set_phase(&id, Phase::Connecting);
                enter(&id);
            }
        }
    };

    let initial = name.clone();
    let of = computed(move || chat::conversation(&conversation));
    let now = ticking(phase);
    let status = light(move || match phase.get() {
        Some(Phase::Incoming) if video => tr!("{starter} gọi video nhóm", starter),
        Some(Phase::Incoming) => tr!("{starter} gọi nhóm", starter),
        Some(Phase::Calling) if met.get() => tr!("Đang chờ người khác…").to_owned(),
        Some(Phase::Calling) if rings.get() => tr!("Đang đổ chuông…").to_owned(),
        Some(Phase::Calling) => tr!("Đang gọi…").to_owned(),
        Some(Phase::Connecting) => tr!("Đang kết nối…").to_owned(),
        Some(Phase::Connected(since)) => {
            tr!("{0} người · {1}", others.get() + 1, ui::clock((now.get() - since) / 1000.0))
        }
        Some(Phase::Over(why)) => why.to_owned(),
        None => String::new(),
    });
    let open = move || seat.get().is_some() && !matches!(phase.get(), None | Some(Phase::Over(_)));
    layout(
        ui::conversation_avatar(move || initial.clone(), of, || nsh_base::theme().background),
        name,
        status.text_size(px(16.0)).opacity(0.8),
        Parts { page, says, open: open.into_reactive(), video, loud: true },
        move || phase.get() == Some(Phase::Incoming),
        answer,
        hang_up,
    )
}

/// Asks the server who is there and what they say, until the user leaves: at
/// once when told, and now and then in case a word was lost.
async fn follow(
    id: &str,
    seat: i64,
    page: ElementRef,
    ready: Signal<bool>,
    (others, met, rings): (Signal<usize>, Signal<bool>, Signal<bool>),
    nudged: async_channel::Receiver<()>,
) {
    let mut after = 0;
    let mut alone_since = Some(unix_ms());
    let now = || untracked(super::current).filter(|call| call.id == id).map(|call| call.phase);
    loop {
        // Signals wait on the server until the page can take them.
        let taking = ready.get_untracked();
        let answer = async {
            db::follow_group_call(&session::token().await?, seat, taking.then_some(after)).await
        };
        let answer = answer.await;
        let phase = now();
        if matches!(phase, None | Some(Phase::Over(_))) {
            return;
        }
        match answer {
            // Or the user was taken out of the group, or is there on another
            // device.
            Ok(call) if call.state == "ended" => return over(id, tr!("Cuộc gọi đã kết thúc.")),
            Ok(call) => {
                others.set(call.people.len());
                rings.set(call.rings);
                if call.people.is_empty() {
                    alone_since.get_or_insert_with(unix_ms);
                    if phase != Some(Phase::Calling) {
                        set_phase(id, Phase::Calling);
                    }
                } else {
                    alone_since = None;
                    met.set(true);
                    if phase == Some(Phase::Calling) {
                        set_phase(id, Phase::Connecting);
                    }
                }
                if taking {
                    page.post_message(json!({ "people": call.people }).to_string());
                    for signal in call.signals {
                        after = signal.id;
                        page.post_message(json!({ "signal": signal }).to_string());
                    }
                }
            }
            Err(error) => log::warn!("call: {error:?}"),
        }
        if alone_since.is_some_and(|since| unix_ms() - since > ALONE_MS) {
            end(End::Seat(seat));
            return over(id, if met.get_untracked() { tr!("Mọi người đã rời cuộc gọi.") } else { tr!("Không có ai trả lời.") });
        }
        let wait = if matches!(now(), Some(Phase::Connected(_))) { 10 } else { 3 };
        let _ = select(pin!(timer(Duration::from_secs(wait))), pin!(nudged.recv())).await;
        while nudged.try_recv().is_ok() {}
    }
}

/// Does what the page asks.
async fn hear(
    id: &str,
    (seat, video): (i64, bool),
    page: ElementRef,
    (ready, carriers): (Signal<bool>, Signal<Option<Vec<Value>>>),
    said: Said,
) {
    match said {
        Said::Ready => {
            page.post_message(json!({ "start": { "me": seat, "video": video, "group": true } }).to_string());
            page.post_message(json!({ "ice": ice(carriers).await }).to_string());
            ready.set(true);
            super::told(id);
        }
        Said::Signal { seat: to, kind, data } => {
            for _ in 0..5 {
                let sent = async {
                    db::send_group_signal(&session::token().await?, seat, to, &kind, &data).await
                };
                match sent.await {
                    Err(error) if ApiError::is_temporary(&error) => timer(Duration::from_secs(1)).await,
                    _ => break,
                }
            }
        }
        // The page shows how each of them is; here counts the first.
        Said::State { value } => {
            let phase = untracked(super::current).map(|call| call.phase);
            if value == "connected" && phase == Some(Phase::Connecting) {
                set_phase(id, Phase::Connected(unix_ms()));
            }
            if value != "connected" {
                super::told(id);
            }
        }
        Said::Error { name } => {
            log::warn!("call: no media: {name}");
            end(End::Seat(seat));
            over(id, no_media(&name));
        }
    }
}
