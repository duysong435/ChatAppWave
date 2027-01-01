//! Snaps on their way to the server. The page that took one does not wait for
//! it: it goes by itself, and for a few seconds it can be taken back, before the
//! server is told and so before anybody could see it. They outlast the app.

use std::time::Duration;

use nsh_core::{platform::Lifecycle, prelude::*, storage::Storage};
use serde::{Deserialize, Serialize};

use super::{Start, refresh, start_with};
use crate::{
    media, session,
    supabase::{
        ApiError,
        posts::Picture,
        snaps as server,
        storage::{self, Bucket},
    },
};

const KEPT: &str = "snaps:leaving";
/// So long the user can take one back. Shorter in the tests.
const TAKE_BACK: Duration = Duration::from_millis(if cfg!(test) { 1000 } else { 5000 });
const STEP: Duration = Duration::from_millis(100);
/// Between two attempts, as for messages.
const RETRY: Duration = Duration::from_millis(if cfg!(test) { 500 } else { 5000 });
/// So often a server that is there may fail, before the user has to say.
const FAULTS: u32 = 5;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Stage {
    /// The user can take it back.
    Waits,
    /// One kept from before the app was closed goes at once.
    #[default]
    Goes,
    /// It is tried again and again.
    Offline,
    /// The user tries again, or gives it up.
    Failed(&'static str),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Leaving {
    pub(crate) picture: Picture,
    pub(crate) body: String,
    /// `None`: all friends.
    pub(crate) to: Option<Vec<String>>,
    /// It answers one of a friend: whom it is for says nothing of the next one.
    #[serde(default)]
    pub(crate) answers: bool,
    #[serde(skip)]
    pub(crate) stage: Stage,
}

#[derive(Clone, Default)]
struct All(Vec<Leaving>);

fn state() -> Signal<All> {
    global::<All>()
}

/// Those on their way, the oldest first (tracked).
pub(crate) fn all() -> Vec<Leaving> {
    state().with(|all| all.0.clone())
}

fn one(id: &str) -> Option<Leaving> {
    state().with_untracked(|all| all.0.iter().find(|one| one.picture.id == id).cloned())
}

fn change(change: impl FnOnce(&mut Vec<Leaving>)) {
    state().update(|all| change(&mut all.0));
    let all = state().get_untracked().0;
    if all.is_empty() {
        return Storage::remove_item(KEPT);
    }
    let saved = serde_json::to_string(&all).is_ok_and(|text| Storage::set_item(KEPT, text).is_ok());
    if !saved {
        log::error!("the snaps on their way could not be kept");
    }
}

fn set_stage(id: &str, stage: Stage) {
    state().update(|all| all.0.iter_mut().filter(|one| one.picture.id == id).for_each(|one| one.stage = stage));
}

fn kept() -> Vec<Leaving> {
    Storage::get_item(KEPT).and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

/// Whose files are nowhere but on this device.
pub(crate) fn unsent_files() -> Vec<String> {
    kept().into_iter().map(|one| one.picture.id).collect()
}

/// Sends the picture kept under its id, unless it is taken back.
pub(crate) fn send(picture: Picture, body: &str, to: Option<Vec<String>>, answers: bool) {
    let id = picture.id.clone();
    change(|all| all.push(Leaving { picture, body: body.to_owned(), to, answers, stage: Stage::Waits }));
    go(id);
}

pub(crate) fn try_again(id: &str) {
    if one(id).is_some_and(|one| matches!(one.stage, Stage::Failed(_))) {
        set_stage(id, Stage::Goes);
        go(id.to_owned());
    }
}

pub(crate) fn give_up(id: &str) {
    if one(id).is_some_and(|one| one.stage != Stage::Goes) {
        change(|all| all.retain(|one| one.picture.id != id));
        media::forget(id);
    }
}

/// Back to the page that sends it, to be changed or dropped; whether it was not
/// too late.
pub(crate) fn take_back(id: &str) -> bool {
    let Some(mut one) = one(id).filter(|one| one.stage == Stage::Waits) else {
        return false;
    };
    // What was uploaded under the old id is deleted meanwhile.
    one.picture.id = uuid::Uuid::new_v4().to_string();
    media::duplicate(id, &one.picture.id);
    give_up(id);
    start_with(Start::Back(one));
    true
}

/// Those that did not get away before the app was closed.
pub(super) fn resume() {
    let kept = kept();
    let ids: Vec<_> = kept.iter().map(|one| one.picture.id.clone()).collect();
    state().set(All(kept));
    ids.into_iter().for_each(go);
}

pub(super) fn reset() {
    Storage::remove_item(KEPT);
    state().set(All::default());
}

fn go(id: String) {
    // The page that asks for it closes.
    Owner::detached().run(|| {
        spawn(async move {
            let Some(Leaving { picture, body, to, stage, .. }) = one(&id) else {
                return;
            };
            // Meanwhile, so that it is gone as soon as it may.
            let (done, uploaded) = async_channel::bounded(1);
            let early = picture.clone();
            spawn(async move { drop(done.send(upload(&early).await).await) });
            if stage == Stage::Waits {
                wait(&id).await;
            }
            // Not to be taken back from here on.
            set_stage(&id, Stage::Goes);
            let mut uploaded = uploaded.recv().await.unwrap_or(Err(ApiError::Missing));
            let (mut faults, mut asked) = (0, false);
            while one(&id).is_some() {
                let sent = match &uploaded {
                    Ok(()) => {
                        asked = true;
                        async { server::create(&session::token().await?, &picture, &body, to.as_deref()).await }.await
                    }
                    Err(error) => Err(error.clone()),
                };
                let Err(error) = sent else {
                    // Unless it was given up while it was under way.
                    if one(&id).is_some() {
                        return arrived(&id).await;
                    }
                    break;
                };
                log::warn!("a snap was not sent: {error:?}");
                faults += u32::from(error != ApiError::Network);
                if !error.is_temporary() || faults >= FAULTS {
                    set_stage(&id, Stage::Failed(error.message()));
                    return;
                }
                set_stage(&id, Stage::Offline);
                timer(RETRY).await;
                if uploaded.is_err() && one(&id).is_some() {
                    uploaded = upload(&picture).await;
                }
            }
            // The server may have it though its answer was lost.
            if asked {
                let deleted = async { server::delete(&session::token().await?, &id).await };
                if let Err(error) = deleted.await {
                    log::info!("a snap that was given up was not there: {error:?}");
                }
            }
            if uploaded.is_ok() {
                clean_up(&picture).await;
            }
        });
    });
}

async fn arrived(id: &str) {
    change(|all| all.retain(|one| one.picture.id != id));
    // That the list could not be loaded is no reason to try again.
    if let Err(error) = refresh().await {
        log::warn!("the snaps are not up to date: {error:?}");
    }
}

/// Again is fine: the server says that it has it.
async fn upload(picture: &Picture) -> Result<(), ApiError> {
    media::upload(&session::token().await?, &picture.file(&untracked(session::user_id))).await
}

/// Until the user can take it back no more. Who leaves the app is done with it,
/// and Android may stop the app soon.
async fn wait(id: &str) {
    let mut left = TAKE_BACK;
    while !left.is_zero() && one(id).is_some() && untracked(lifecycle) != Lifecycle::Background {
        timer(STEP).await;
        left = left.saturating_sub(STEP);
    }
}

async fn clean_up(picture: &Picture) {
    let path = picture.file(&untracked(session::user_id)).path;
    let deleted = async { storage::delete(&session::token().await?, Bucket::Media, &[path]).await };
    // The server names one that stays as lost, a day later.
    if let Err(error) = deleted.await {
        log::warn!("the picture of a snap that was taken back stays for now: {error:?}");
    }
}
