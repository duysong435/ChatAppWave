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

#[derive(Clone, Default)]
struct State {
    now: Option<Played>,
    asked: Option<Sender<(String, String)>>,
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
    if let Some(asked) = state().with_untracked(|state| state.asked.clone()) {
        let _ = asked.try_send((id.to_owned(), path.to_owned()));
    }
}

pub(super) fn run() {
    let (sender, asked) = async_channel::unbounded::<(String, String)>();
    state().set(State { now: None, asked: Some(sender) });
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
            // The sender is gone: signed out.
            let Some((id, path)) = request else {
                return;
            };
            if let Some((playing, player)) = &current {
                if *playing == id {
                    if played_now(&id) { player.pause() } else { player.play() }
                    continue;
                }
                player.close();
            }
            let player = audio_player(&path, PlayerSettings::default());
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
