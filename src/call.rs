//! Calls between two people, and in groups. The media goes from device to
//! device (WebRTC, in a web view), in a group between every two of them; the
//! database rings, and carries what the devices need to find each other.

#[cfg_attr(target_os = "android", path = "call/android.rs")]
#[cfg_attr(not(target_os = "android"), path = "call/none.rs")]
mod system;
mod group;
mod ring;
mod screen;

use std::{cell::Cell, time::Duration};

use async_channel::Sender;
use nsh_core::{platform::Lifecycle, prelude::*};

// The tests have no web view besides that of a call.
#[cfg_attr(test, allow(unused_imports))]
pub(crate) use screen::ORIGIN;
pub(crate) use screen::screen;

use crate::{
    chat_head, push, session,
    supabase::{ApiError, db, db::GroupCall},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Phase {
    /// They ring here.
    Incoming,
    /// It rings there; in a group: nobody else is there.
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
    pub(crate) group: Option<Group>,
}

/// What a call in a group has besides. The `name` of the call is the group's.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Group {
    /// Who rings here.
    starter: String,
    /// The user's place in the call, once the server gave one.
    seat: Option<i64>,
}

/// What the server is still to hear.
enum End {
    /// A call between two is over.
    Call(String),
    /// The user leaves a group call.
    Seat(i64),
    /// A group call is not to ring for the user.
    Decline(String),
}

#[derive(Clone, Default)]
struct State {
    call: Option<Call>,
    /// The calls going on in the user's groups.
    ongoing: Vec<GroupCall>,
    /// The call the user answered before the app knew of it.
    answers: Option<String>,
    /// The last call that was here: it does not ring again.
    past: Option<String>,
    /// Outlives the screen of a call.
    owner: Option<Owner>,
    /// Wakes the screen of the call: something changed on the server.
    nudge: Option<Sender<()>>,
    /// Asks whether somebody is calling.
    check: Option<Sender<()>>,
    ends: Option<Sender<End>>,
    /// The screen stays on without a call too.
    awake: bool,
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

/// Keeps the screen on, or no longer, outside of a call.
pub(crate) fn keep_awake(on: bool) {
    state().update(|state| state.awake = on);
}

/// Gets the window ready for a page with a camera, that of a call or of a round
/// video. A bubble has a window of its own, and may run without the app.
pub(crate) fn prepare() {
    spawn(system::allow_media());
    let awake = computed(|| current().is_some() || state().with(|state| state.awake));
    effect(move || {
        spawn(system::keep_awake(awake.get()));
    });
}

/// Whether there is a call, or one answered outside the app is about to show.
pub(crate) fn busy() -> bool {
    state().with(|state| state.call.is_some() || state.answers.is_some())
}

fn set_phase(id: &str, phase: Phase) {
    state().update(|state| {
        if let Some(call) = state.call.as_mut().filter(|call| call.id == id) {
            call.phase = phase;
        }
    });
}

/// Calls the other person of a chat of two. A bubble has no place for a call: it
/// leads to the app.
pub(crate) fn start(conversation: &str, name: &str, peer: Option<String>, video: bool) {
    if chat_head::here() {
        return chat_head::open_app(conversation);
    }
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
        group: None,
    };
    state().update(|state| state.call = Some(call));
}

/// The call going on in a group.
pub(crate) fn ongoing(conversation: &str) -> Option<GroupCall> {
    state().with(|state| state.ongoing.iter().find(|call| call.conversation_id == conversation).cloned())
}

/// Calls a group, or joins the call it has.
pub(crate) fn start_group(conversation: &str, name: &str, video: bool) {
    if state().with_untracked(|state| state.call.is_some()) {
        return;
    }
    let there = untracked(|| ongoing(conversation));
    let id = there.as_ref().map_or_else(|| uuid::Uuid::new_v4().to_string(), |call| call.id.clone());
    let call = Call {
        id: id.clone(),
        conversation: conversation.to_owned(),
        name: name.to_owned(),
        peer: None,
        video: there.as_ref().map_or(video, |call| call.video),
        mine: there.is_none(),
        phase: if there.is_some() { Phase::Connecting } else { Phase::Calling },
        group: Some(Group::default()),
    };
    state().update(|state| state.call = Some(call));
    enter(&id);
}

/// Gets the user a seat in the group call shown; gives it back if they hung
/// up meanwhile.
fn enter(id: &str) {
    let Some(call) = untracked(current).filter(|call| call.id == id) else {
        return;
    };
    outlive(async move {
        let made = async {
            let token = session::token().await?;
            if call.mine {
                db::start_group_call(&token, &call.id, &call.conversation, call.video).await
            } else {
                db::join_group_call(&token, &call.id).await
            }
        };
        match made.await {
            Ok(seat) => {
                let mut taken = false;
                state().update(|state| {
                    let here = state.call.as_mut().filter(|now| now.id == call.id);
                    let here = here.filter(|now| !matches!(now.phase, Phase::Over(_)));
                    if let Some(group) = here.and_then(|now| now.group.as_mut()) {
                        // An older one is no more: the server gives one each.
                        group.seat = Some(seat);
                        taken = true;
                    }
                });
                if !taken {
                    end(End::Seat(seat));
                }
            }
            Err(ApiError::Refused { code, .. }) if code == "CW005" && !call.mine => {
                over(&call.id, tr!("Cuộc gọi đã kết thúc."));
            }
            Err(error) => over(&call.id, error.message()),
        }
    });
}

/// Runs `work` for as long as the user is signed in.
fn outlive(work: impl Future<Output = ()> + 'static) {
    if let Some(owner) = state().with_untracked(|state| state.owner) {
        owner.run(|| spawn(work));
    }
}

/// Says why a call is over, for a moment.
fn over(id: &str, why: &'static str) {
    set_phase(id, Phase::Over(why));
    let id = id.to_owned();
    outlive(async move {
        timer(Duration::from_millis(1800)).await;
        if untracked(current).is_some_and(|call| call.id == id && matches!(call.phase, Phase::Over(_))) {
            close(&id);
        }
    });
}

/// Something about call `id` changed on the server.
pub(crate) fn told(id: &str) {
    state().with_untracked(|state| {
        let here = state.call.as_ref().is_some_and(|call| call.id == id);
        // One that joined the call of a group may know it by another id.
        let group = state.call.as_ref().is_some_and(|call| call.group.is_some());
        if let Some(nudge) = state.nudge.as_ref().filter(|_| here || group) {
            let _ = nudge.try_send(());
        }
        if let Some(check) = state.check.as_ref().filter(|_| !here || group) {
            let _ = check.try_send(());
        }
    });
}

/// Finds out whether somebody is calling.
pub(crate) fn check() {
    if let Some(check) = state().with_untracked(|state| state.check.clone()) {
        let _ = check.try_send(());
    }
}

/// The user answered a call outside the app.
pub(crate) fn answer_soon(id: String) {
    state().update(|state| state.answers = Some(id));
    check();
}

/// Whether the call that rings here was answered outside the app.
fn answered_outside() -> bool {
    state().with(|state| {
        let ringing = state.call.as_ref().filter(|call| call.phase == Phase::Incoming);
        ringing.is_some_and(|call| state.answers.as_ref() == Some(&call.id))
    })
}

/// Tells the server, after the screen of the call is gone too.
fn end(what: End) {
    if let Some(ends) = state().with_untracked(|state| state.ends.clone()) {
        let _ = ends.try_send(what);
    }
}

fn close(id: &str) {
    state().update(|state| {
        if state.call.as_ref().is_some_and(|call| call.id == id) {
            state.call = None;
            state.answers = None;
            state.past = Some(id.to_owned());
        }
    });
}

/// Hears of calls and ends them, while its owner lives.
pub(crate) fn run() {
    let (check, checks) = async_channel::unbounded::<()>();
    let (ends, ended) = async_channel::unbounded::<End>();
    let owner = Some(Owner::current());
    state().set(State { check: Some(check), ends: Some(ends), owner, ..State::default() });
    spawn(async move {
        while checks.recv().await.is_ok() {
            while checks.try_recv().is_ok() {}
            let looked = (look().await, look_in_groups().await);
            // The call answered outside may be over by now.
            if matches!(looked, (Ok(()), Ok(()))) && !untracked(answered_outside) {
                state().update(|state| state.answers = None);
            }
        }
    });
    spawn(async move {
        while let Ok(what) = ended.recv().await {
            for _ in 0..5 {
                let done = async {
                    let token = session::token().await?;
                    match &what {
                        End::Call(id) => db::end_call(&token, id).await,
                        End::Seat(seat) => db::leave_group_call(&token, *seat).await,
                        End::Decline(id) => db::decline_group_call(&token, id).await,
                    }
                };
                match done.await {
                    Err(error) if error.is_temporary() => timer(Duration::from_secs(2)).await,
                    _ => break,
                }
            }
        }
    });
    let on = computed(|| current().is_some());
    let was = Cell::new(false);
    effect(move || {
        let on = on.get();
        if was.replace(on) && !on {
            spawn(system::end_audio());
        }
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
        push::dismiss(&incoming.id);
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
                group: None,
            });
        }
    });
    Ok(())
}

async fn look_in_groups() -> Result<(), ApiError> {
    let ongoing = db::my_group_calls(&session::token().await?).await?;
    let (past, here) = state().with_untracked(|state| (state.past.clone(), state.call.clone()));
    let ringing = ongoing.iter().find(|call| call.ringing && past.as_ref() != Some(&call.id)).cloned();
    if let Some(call) = ringing.as_ref().filter(|_| untracked(lifecycle) == Lifecycle::Active) {
        push::dismiss(&call.id);
    }
    // It ended, or the user answered or declined on another device.
    let silent = here.filter(|call| {
        call.group.is_some()
            && call.phase == Phase::Incoming
            && !ongoing.iter().any(|other| other.ringing && other.id == call.id)
    });
    state().update(|state| {
        state.ongoing = ongoing;
        if state.call.is_some() && state.call == silent {
            state.call = None;
        }
        if let Some(call) = ringing.filter(|_| state.call.is_none()) {
            state.call = Some(Call {
                id: call.id,
                conversation: call.conversation_id,
                name: call.title,
                peer: None,
                video: call.video,
                mine: false,
                phase: Phase::Incoming,
                group: Some(Group { starter: call.starter_name, seat: None }),
            });
        }
    });
    Ok(())
}
