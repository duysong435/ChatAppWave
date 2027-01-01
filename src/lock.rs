//! The app's lock on this device: a PIN, and the phone's own way to unlock.
//! It keeps out who holds the unlocked phone; the messages stay readable for
//! whoever can read the app's files. Signing out removes it.

#[cfg(target_os = "android")]
#[path = "lock/android.rs"]
mod platform;

/// Where the app cannot ask the device.
#[cfg(not(target_os = "android"))]
mod platform {
    pub(super) fn available() -> bool {
        false
    }
    pub(super) async fn confirm() -> bool {
        false
    }
    pub(super) async fn hide_from_recents(_hidden: bool) {}
}

use std::num::NonZeroU32;

use nsh_core::{platform::Lifecycle, prelude::*, storage::Storage, time::unix_ms};
use ring::pbkdf2;
use serde::{Deserialize, Serialize};

const KEY: &str = "lock";
pub(crate) const LENGTH: usize = 6;
const ROUNDS: NonZeroU32 = NonZeroU32::new(120_000).unwrap();
/// Wrong PINs before the user has to wait, and the first wait; it doubles.
const FREE: u32 = 5;
const WAIT_MS: f64 = 30_000.0;
const MOST_DOUBLINGS: u32 = 7;

/// How long the app may be out of sight before it locks, in seconds.
pub(crate) const AFTER: [(u32, &str); 4] =
    [(0, "Ngay"), (60, "1 phút"), (300, "5 phút"), (3600, "1 giờ")];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Saved {
    salt: Vec<u8>,
    hash: Vec<u8>,
    after: u32,
    /// Whether the phone's own unlocking opens the app too.
    device: bool,
    wrong: u32,
    /// No PIN is taken before this time.
    until: f64,
}

#[derive(Clone, Default)]
struct State {
    saved: Option<Saved>,
    locked: bool,
    /// Since when the app is out of sight.
    left: Option<f64>,
}

/// Why a PIN did not open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Refused {
    Wrong,
    /// Too many were wrong: this many seconds are left.
    Wait(u32),
}

impl Refused {
    pub(crate) fn message(self) -> String {
        match self {
            Self::Wrong => tr!("Mã PIN không đúng.").to_owned(),
            Self::Wait(seconds) if seconds > 90 => tr!("Sai quá nhiều lần. Thử lại sau {0} phút.", seconds.div_ceil(60)),
            Self::Wait(seconds) => tr!("Sai quá nhiều lần. Thử lại sau {seconds} giây.", seconds),
        }
    }
}

fn state() -> Signal<State> {
    global::<State>()
}

/// Takes up the lock of an earlier run: the app starts locked.
pub(crate) fn restore() {
    let saved = kept();
    state().set(State { locked: saved.is_some(), saved, left: None });
}

fn kept() -> Option<Saved> {
    // One that cannot be read opens with no PIN, only by signing in again.
    Storage::get_item(KEY).map(|text| serde_json::from_str(&text).unwrap_or_default())
}

pub(crate) fn reset() {
    Storage::remove_item(KEY);
    state().set(State::default());
}

pub(crate) fn on() -> bool {
    state().with(|state| state.saved.is_some())
}

pub(crate) fn locked() -> bool {
    state().with(|state| state.locked)
}

pub(crate) fn after() -> u32 {
    state().with(|state| state.saved.as_ref().map_or(0, |saved| saved.after))
}

/// Whether the phone's own unlocking opens the app.
pub(crate) fn by_device() -> bool {
    state().with(|state| state.saved.as_ref().is_some_and(|saved| saved.device)) && platform::available()
}

pub(crate) fn device_can() -> bool {
    platform::available()
}

/// Locks after the app was out of sight, while its owner lives. Each copy of the
/// app opens by itself, but they count the wrong PINs together.
pub(crate) fn run() {
    Storage::on_change(|change| {
        if change.key().is_some_and(|key| key != KEY) {
            return;
        }
        match kept() {
            Some(saved) => state().update(|state| state.saved = Some(saved)),
            None => state().set(State::default()),
        }
    });
    effect(|| {
        let now = lifecycle();
        untracked(|| follow(now, unix_ms()));
    });
    let hidden = computed(on);
    effect(move || {
        let hidden = hidden.get();
        spawn(platform::hide_from_recents(hidden));
    });
}

fn follow(lifecycle: Lifecycle, now: f64) {
    if !on() || lifecycle == Lifecycle::Inactive {
        return;
    }
    let after = f64::from(after()) * 1000.0;
    state().update(|state| match lifecycle {
        Lifecycle::Background => {
            state.left.get_or_insert(now);
            state.locked |= after == 0.0;
        }
        _ => {
            if let Some(left) = state.left.take() {
                // A clock that was set back does not keep it open.
                state.locked |= now < left || now - left >= after;
            }
        }
    });
}

fn open() {
    state().update(|state| {
        state.locked = false;
        // Asking the phone took the app out of sight.
        state.left = None;
    });
}

/// Changes what is kept. Whether that was written.
fn change(edit: impl FnOnce(&mut Saved)) -> bool {
    let Some(mut saved) = state().with_untracked(|state| state.saved.clone()) else {
        return false;
    };
    edit(&mut saved);
    keep(saved)
}

fn keep(saved: Saved) -> bool {
    let written = serde_json::to_string(&saved).is_ok_and(|text| Storage::set_item(KEY, text).is_ok());
    if written {
        state().update(|state| state.saved = Some(saved));
    } else {
        log::error!("the lock could not be saved");
    }
    written
}

/// Turns the lock on, or gives it another PIN. Whether that was saved.
pub(crate) async fn set_pin(pin: String) -> bool {
    let salt = uuid::Uuid::new_v4().as_bytes().to_vec();
    let salted = salt.clone();
    let hash = apart(move || {
        let mut hash = vec![0; 32];
        pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA256, ROUNDS, &salted, pin.as_bytes(), &mut hash);
        hash
    })
    .await;
    let Some(hash) = hash else {
        return false;
    };
    let before = state().with_untracked(|state| state.saved.clone());
    let kept = before.unwrap_or(Saved { device: platform::available(), after: 60, ..Saved::default() });
    keep(Saved { salt, hash, wrong: 0, until: 0.0, ..kept })
}

pub(crate) fn set_after(seconds: u32) {
    change(|saved| saved.after = seconds);
}

pub(crate) fn set_by_device(on: bool) {
    change(|saved| saved.device = on);
}

/// Seconds until a PIN is taken again.
fn wait(saved: &Saved, now: f64) -> Option<u32> {
    // No longer than the wait itself, whatever became of the clock.
    let left = (saved.until - now).min(penalty(saved.wrong));
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    (left > 0.0).then(|| (left / 1000.0).ceil() as u32)
}

fn penalty(wrong: u32) -> f64 {
    if wrong < FREE { 0.0 } else { WAIT_MS * f64::from(1_u32 << (wrong - FREE).min(MOST_DOUBLINGS)) }
}

/// Checks a PIN, and counts a wrong one.
pub(crate) async fn check(pin: String) -> Result<(), Refused> {
    let Some(saved) = state().with_untracked(|state| state.saved.clone()) else {
        return Ok(());
    };
    if let Some(seconds) = wait(&saved, unix_ms()) {
        return Err(Refused::Wait(seconds));
    }
    let Saved { salt, hash, .. } = saved;
    let right = apart(move || {
        pbkdf2::verify(pbkdf2::PBKDF2_HMAC_SHA256, ROUNDS, &salt, pin.as_bytes(), &hash).is_ok()
    })
    .await;
    if right == Some(true) {
        change(|saved| (saved.wrong, saved.until) = (0, 0.0));
        return Ok(());
    }
    change(|saved| {
        saved.wrong = saved.wrong.saturating_add(1);
        saved.until = unix_ms() + penalty(saved.wrong);
    });
    let now = state().with_untracked(|state| state.saved.as_ref().and_then(|saved| wait(saved, unix_ms())));
    Err(now.map_or(Refused::Wrong, Refused::Wait))
}

/// Opens the app with a PIN.
pub(crate) async fn unlock(pin: String) -> Result<(), Refused> {
    check(pin).await?;
    open();
    Ok(())
}

/// Asks the phone who holds it, and opens the app if it knows them.
pub(crate) async fn ask_device() {
    if untracked(by_device) && platform::confirm().await {
        open();
    }
}

/// Runs what takes a while on a thread of its own.
async fn apart<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (sender, result) = async_channel::bounded(1);
    std::thread::spawn(move || drop(sender.try_send(work())));
    result.recv().await.ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_wrong_pin_after_the_fifth_costs_more() {
        assert_eq!(penalty(4), 0.0);
        assert_eq!(penalty(5), 30_000.0);
        assert_eq!(penalty(6), 60_000.0);
        assert_eq!(penalty(1000), 30_000.0 * 128.0);
    }

    #[test]
    fn a_clock_set_back_does_not_make_the_wait_longer() {
        let saved = Saved { wrong: 5, until: 1_000_000.0, ..Saved::default() };
        assert_eq!(wait(&saved, 990_000.0), Some(10));
        assert_eq!(wait(&saved, 0.0), Some(30));
        assert_eq!(wait(&saved, 1_000_001.0), None);
    }
}
