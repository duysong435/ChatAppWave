//! The Supabase project the app talks to, compiled in by `build.rs`.

#[cfg(not(test))]
pub(crate) const SUPABASE_URL: &str = env!("SUPABASE_URL");
#[cfg(not(test))]
pub(crate) const SUPABASE_KEY: &str = env!("SUPABASE_PUBLISHABLE_KEY");

#[cfg(test)]
pub(crate) const SUPABASE_URL: &str = "https://test.supabase.co";
#[cfg(test)]
pub(crate) const SUPABASE_KEY: &str = "sb_publishable_test";

pub(crate) fn configured() -> bool {
    !SUPABASE_URL.is_empty() && !SUPABASE_KEY.is_empty()
}

pub(crate) fn base_url() -> &'static str {
    SUPABASE_URL.trim_end_matches('/')
}
