//! Birthdays, a day and a month: the user's own and their friends'. Nobody else
//! learns of them.

use chrono::{Datelike, Local, NaiveDate};
use nsh_core::prelude::*;

use crate::{
    session,
    supabase::{
        ApiError,
        db::{self, Birthday},
    },
};

/// How many days ahead a birthday shows.
const AHEAD: i64 = 7;

/// `None` until they were fetched.
#[derive(Clone, Default)]
struct Known(Option<Vec<Birthday>>);

fn state() -> Signal<Known> {
    global::<Known>()
}

pub(crate) fn reset() {
    state().set(Known::default());
}

pub(crate) async fn refresh() -> Result<(), ApiError> {
    let list = db::birthdays(&session::token().await?).await?;
    if session::signed_in() {
        state().set(Known(Some(list)));
    }
    Ok(())
}

pub(crate) fn loaded() -> bool {
    state().with(|known| known.0.is_some())
}

/// The user's own, as month and day (tracked).
pub(crate) fn mine() -> Option<(u32, u32)> {
    let me = session::user_id();
    state().with(|known| known.0.iter().flatten().find(|one| one.user_id == me).map(|one| (one.month, one.day)))
}

pub(crate) async fn set(day: Option<(u32, u32)>) -> Result<(), ApiError> {
    db::set_birthday(&session::token().await?, day).await?;
    refresh().await
}

/// The friends whose birthday is today or in the next days, the nearest first,
/// with how many days are left (tracked).
pub(crate) fn soon() -> Vec<(String, i64)> {
    let (me, today) = (session::user_id(), Local::now().date_naive());
    let mut soon: Vec<_> = state().with(|known| {
        let others = known.0.iter().flatten().filter(|one| one.user_id != me);
        others.map(|one| (one.user_id.clone(), days_left(today, one.month, one.day))).collect()
    });
    soon.retain(|(_, left)| *left <= AHEAD);
    soon.sort_by_key(|(_, left)| *left);
    soon
}

fn days_left(today: NaiveDate, month: u32, day: u32) -> i64 {
    // 29 February is kept on the 28th in other years.
    let on = |year| {
        NaiveDate::from_ymd_opt(year, month, day).or_else(|| NaiveDate::from_ymd_opt(year, month, day.saturating_sub(1)))
    };
    let next = on(today.year()).filter(|at| *at >= today).or_else(|| on(today.year() + 1));
    next.map_or(i64::MAX, |at| (at - today).num_days())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_birthday_is_counted_to() {
        let on = |year, month, day| NaiveDate::from_ymd_opt(year, month, day).unwrap();
        assert_eq!(days_left(on(2026, 12, 30), 12, 30), 0);
        assert_eq!(days_left(on(2026, 12, 30), 1, 2), 3);
        assert_eq!(days_left(on(2026, 12, 30), 12, 29), 364);
        assert_eq!(days_left(on(2027, 2, 27), 2, 29), 1);
        assert_eq!(days_left(on(2028, 2, 27), 2, 29), 2);
    }
}
