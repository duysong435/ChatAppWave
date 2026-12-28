//! The Supabase project the app talks to, compiled in by `build.rs`.

#[cfg(not(test))]
pub(crate) const SUPABASE_URL: &str = env!("SUPABASE_URL");
#[cfg(not(test))]
pub(crate) const SUPABASE_KEY: &str = env!("SUPABASE_PUBLISHABLE_KEY");

#[cfg(test)]
pub(crate) const SUPABASE_URL: &str = "https://test.supabase.co";
#[cfg(test)]
pub(crate) const SUPABASE_KEY: &str = "sb_publishable_test";

/// Tells a device its address as others see it, for calls.
pub(crate) const STUN_URL: &str = "stun:stun.l.google.com:19302";
/// A server that carries the media of calls between devices that cannot reach
/// each other; empty if there is none.
pub(crate) const TURN_URL: &str = env!("TURN_URL");
pub(crate) const TURN_USERNAME: &str = env!("TURN_USERNAME");
pub(crate) const TURN_PASSWORD: &str = env!("TURN_PASSWORD");

pub(crate) fn configured() -> bool {
    !SUPABASE_URL.is_empty() && !SUPABASE_KEY.is_empty()
}

pub(crate) fn base_url() -> &'static str {
    SUPABASE_URL.trim_end_matches('/')
}
