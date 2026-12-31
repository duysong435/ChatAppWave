//! Voice messages play one at a time, also when their page is left.

use std::time::Duration;

use async_channel::Sender;
use futures_util::future::{Either, select};
use nsh_core::{
    audio::{AudioEvent, PlayerSettings},
    prelude::*,
};

/// The voice message being played or paused.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Played {
    id: String,
    pub(crate) playing: bool,
    pub(crate) position: Duration,
}

const SPEEDS: [f32; 3] = [1.0, 1.5, 2.0];

enum Ask {
    /// Plays or pauses this voice message, whose file is at this path.
    Toggle(String, String),
    /// Goes on at the speed chosen.
    Speed,
    /// Pauses whichever is playing.
    Pause,
}

#[derive(Clone, Default)]
struct State {
    now: Option<Played>,
    asked: Option<Sender<Ask>>,
    /// Which of `SPEEDS`; it stays for the messages after.
    speed: usize,
}

fn state() -> Signal<State> {
    global::<State>()
}

/// How far the voice message of `id` is, if it is the one playing.
pub(crate) fn played(id: &str) -> Option<Played> {
    state().with(|state| state.now.clone().filter(|now| now.id == id))
}

/// Plays or pauses the voice message `id`, whose file is at `path`.
pub(crate) fn toggle(id: &str, path: &str) {
    super::round::pause();
    ask(Ask::Toggle(id.to_owned(), path.to_owned()));
}

pub(super) fn pause() {
    ask(Ask::Pause);
}

/// How fast voice messages play (tracked where it is read).
pub(crate) fn speed() -> f32 {
    SPEEDS[state().with(|state| state.speed)]
}

pub(crate) fn next_speed() {
    state().update(|state| state.speed = (state.speed + 1) % SPEEDS.len());
    ask(Ask::Speed);
}

fn ask(what: Ask) {
    if let Some(asked) = state().with_untracked(|state| state.asked.clone()) {
        let _ = asked.try_send(what);
    }
}

fn settings() -> PlayerSettings {
    let mut settings = PlayerSettings::default();
    settings.rate = untracked(speed);
    settings
}

pub(super) fn run() {
    let (sender, asked) = async_channel::unbounded::<Ask>();
    state().set(State { asked: Some(sender), ..State::default() });
    spawn(async move {
        let mut current: Option<(String, AudioPlayer)> = None;
        loop {
            let request = match &mut current {
                None => asked.recv().await.ok(),
                Some((id, player)) => {
                    let step = {
                        let (request, event) = (std::pin::pin!(asked.recv()), std::pin::pin!(player.next()));
                        match select(request, event).await {
                            Either::Left((request, _)) => Either::Left(request.ok()),
                            Either::Right((event, _)) => Either::Right(event),
                        }
                    };
                    match step {
                        Either::Left(request) => request,
                        Either::Right(event) => {
                            if follow(id, event) {
                                player.close();
                                current = None;
                                state().update(|state| state.now = None);
                            }
                            continue;
                        }
                    }
                }
            };
            let (id, path) = match request {
                Some(Ask::Toggle(id, path)) => (id, path),
                Some(Ask::Speed) => {
                    if let Some((_, player)) = &current {
                        player.set_settings(settings());
                    }
                    continue;
                }
                Some(Ask::Pause) => {
                    if let Some((_, player)) = &current {
                        player.pause();
                    }
                    continue;
                }
                // The sender is gone: signed out.
                None => return,
            };
            if let Some((playing, player)) = &current {
                if *playing == id {
                    if played_now(&id) { player.pause() } else { player.play() }
                    continue;
                }
                player.close();
            }
            let player = audio_player(&path, settings());
            player.play();
            state().update(|state| {
                state.now = Some(Played { id: id.clone(), playing: true, position: Duration::ZERO });
            });
            current = Some((id, player));
        }
    });
}

fn played_now(id: &str) -> bool {
    state().with_untracked(|state| state.now.as_ref().is_some_and(|now| now.id == id && now.playing))
}

/// Shows what happened. Whether it was the end.
fn follow(id: &str, event: Option<AudioEvent>) -> bool {
    let change = |change: &dyn Fn(&mut Played)| {
        state().update(|state| {
            if let Some(now) = state.now.as_mut().filter(|now| now.id == id) {
                change(now);
            }
        });
    };
    match event {
        Some(AudioEvent::Playing) => change(&|now| now.playing = true),
        Some(AudioEvent::Paused) => change(&|now| now.playing = false),
        Some(AudioEvent::Progress { position, .. }) => change(&|now| now.position = position),
        Some(AudioEvent::Failed { message, .. }) => {
            log::warn!("a voice message does not play: {message}");
            return true;
        }
        Some(AudioEvent::Ended) | None => return true,
        Some(_) => {}
    }
    false
}
