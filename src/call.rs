//! Calls between two people. The media goes from device to device (WebRTC, in
//! a web view); the database rings, and carries what the two ends need to
//! find each other.

#[cfg_attr(target_os = "android", path = "call/android.rs")]
#[cfg_attr(not(target_os = "android"), path = "call/none.rs")]
mod system;
mod ring;
mod screen;

use std::time::Duration;

use async_channel::Sender;
use nsh_core::{platform::Lifecycle, prelude::*};

pub(crate) use screen::screen;

use crate::{
    push, session,
    supabase::{ApiError, db},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Phase {
    /// They ring here.
    Incoming,
    /// It rings there.
    Calling,
    /// Answered; the two devices look for each other.
    Connecting,
    /// Since then, by this device's clock.
    Connected(f64),
    /// Over, for this reason; the screen goes in a moment.
    Over(&'static str),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Call {
    pub(crate) id: String,
    pub(crate) conversation: String,
    pub(crate) name: String,
    pub(crate) peer: Option<String>,
    pub(crate) video: bool,
    /// Whether the user made it.
    pub(crate) mine: bool,
    pub(crate) phase: Phase,
}

#[derive(Clone, Default)]
struct State {
    call: Option<Call>,
    /// Wakes the screen of the call: something changed on the server.
    nudge: Option<Sender<()>>,
    /// Asks whether somebody is calling.
    check: Option<Sender<()>>,
    /// Calls to end on the server.
    ends: Option<Sender<String>>,
}

fn state() -> Signal<State> {
    global::<State>()
}

pub(crate) fn reset() {
    state().set(State::default());
}

pub(crate) fn current() -> Option<Call> {
    state().with(|state| state.call.clone())
}

fn set_phase(id: &str, phase: Phase) {
    state().update(|state| {
        if let Some(call) = state.call.as_mut().filter(|call| call.id == id) {
            call.phase = phase;
        }
    });
}

/// Calls the other person of a chat of two.
pub(crate) fn start(conversation: &str, name: &str, peer: Option<String>, video: bool) {
    if state().with_untracked(|state| state.call.is_some()) {
        return;
    }
    let call = Call {
        id: uuid::Uuid::new_v4().to_string(),
        conversation: conversation.to_owned(),
        name: name.to_owned(),
        peer,
        video,
        mine: true,
        phase: Phase::Calling,
    };
    state().update(|state| state.call = Some(call));
}

/// Something about call `id` changed on the server.
pub(crate) fn told(id: &str) {
    state().with_untracked(|state| {
        let here = state.call.as_ref().is_some_and(|call| call.id == id);
        if let Some(sender) = if here { &state.nudge } else { &state.check } {
            let _ = sender.try_send(());
        }
    });
}

/// Finds out whether somebody is calling.
pub(crate) fn check() {
    if let Some(check) = state().with_untracked(|state| state.check.clone()) {
        let _ = check.try_send(());
    }
}

/// Ends a call on the server, after its screen is gone too.
fn end(id: &str) {
    if let Some(ends) = state().with_untracked(|state| state.ends.clone()) {
        let _ = ends.try_send(id.to_owned());
    }
}

fn close(id: &str) {
    state().update(|state| {
        if state.call.as_ref().is_some_and(|call| call.id == id) {
            state.call = None;
        }
    });
}

/// Hears of calls and ends them, while its owner lives.
pub(crate) fn run() {
    let (check, checks) = async_channel::unbounded::<()>();
    let (ends, ended) = async_channel::unbounded::<String>();
    state().set(State { check: Some(check), ends: Some(ends), ..State::default() });
    spawn(async move {
        while checks.recv().await.is_ok() {
            while checks.try_recv().is_ok() {}
            let _ = look().await;
        }
    });
    spawn(async move {
        while let Ok(id) = ended.recv().await {
            for _ in 0..5 {
                let done = async { db::end_call(&session::token().await?, &id).await }.await;
                match done {
                    Err(error) if error.is_temporary() => timer(Duration::from_secs(2)).await,
                    _ => break,
                }
            }
        }
    });
    spawn(system::allow_media());
    let on = computed(|| current().is_some());
    effect(move || {
        let on = on.get();
        spawn(system::keep_awake(on));
    });
    // Somebody may be calling while the app was not in front.
    effect(move || {
        if lifecycle() == Lifecycle::Active {
            self::check();
        }
    });
}

async fn look() -> Result<(), ApiError> {
    let ringing = db::incoming_call(&session::token().await?).await?;
    let Some(incoming) = ringing.into_iter().next() else {
        return Ok(());
    };
    // It rings here now.
    if untracked(lifecycle) == Lifecycle::Active {
        push::dismiss(&incoming.conversation_id);
    }
    state().update(|state| {
        if state.call.is_none() {
            state.call = Some(Call {
                id: incoming.id,
                conversation: incoming.conversation_id,
                name: incoming.caller_name,
                peer: Some(incoming.caller_id),
                video: incoming.video,
                mine: false,
                phase: Phase::Incoming,
            });
        }
    });
    Ok(())
}
