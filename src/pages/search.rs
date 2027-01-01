//! Finding messages, in one conversation or all.

use std::time::Duration;

use chrono::{Datelike, Local, Months, NaiveDate, NaiveTime};
use nsh_base::{button, theme};
use nsh_core::{element::NavPage, prelude::*};

use crate::{
    chat::{self, Jump, cards::in_line},
    hidden, icons, nav, people, session,
    supabase::db::{self, Hit},
    ui,
};

/// The page that searches one conversation.
pub(crate) fn search(conversation: String) -> NavPage {
    let query = signal(String::new());
    let of = conversation.clone();
    ui::titled_page(tr!("Tìm tin nhắn")).child(ui::scroll_body(
        view()
            .child(ui::field(tr!("Nội dung tin nhắn"), query).max_length(100_u32).auto_correct(false))
            .child(when(move || query.with(|query| query.trim().is_empty()), move || days(of.clone())))
            .child(messages(query, Some(conversation))),
    ))
}

/// A month, a day of which leads to its first message.
fn days(conversation: String) -> impl IntoElement {
    let today = Local::now().date_naive();
    let month = signal(today.with_day(1).unwrap_or(today));
    let (busy, error) = (signal(false), signal(None::<&'static str>));
    let turn = move |icon: &'static str, label: &'static str, to: fn(NaiveDate) -> Option<NaiveDate>| {
        ui::icon_button(icon, label, move || {
            if let Some(next) = to(month.get_untracked()).filter(|next| *next <= today) {
                month.set(next);
            }
        })
    };
    let go = move |day: NaiveDate| {
        let conversation = conversation.clone();
        ui::attempt(busy, error, async move {
            let from = day.and_time(NaiveTime::MIN).and_local_timezone(Local).earliest().map(|at| at.to_utc());
            let from = from.unwrap_or_default().format("%Y-%m-%dT%H:%M:%SZ").to_string();
            match db::first_since(&session::token().await?, &conversation, &from).await? {
                Some((id, seq)) => {
                    chat::show(Some(Jump { conversation: conversation.clone(), id, seq }));
                    nav::open_room(&conversation);
                }
                None => drop(error.try_set(Some(tr!("Không có tin nhắn nào từ ngày này.")))),
            }
            Ok(())
        });
    };
    view()
        .gap_2()
        .child(
            view()
                .flex_row()
                .items_center()
                .child(
                    text(move || month.get().format(tr!("Tháng %-m, %Y")).to_string())
                        .flex_1()
                        .text_size(px(16.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || theme().foreground),
                )
                .child(turn(icons::CARET_LEFT, tr!("Tháng trước"), |month| month.checked_sub_months(Months::new(1))))
                .child(turn(icons::CARET_RIGHT, tr!("Tháng sau"), |month| month.checked_add_months(Months::new(1)))),
        )
        .child(view().flex_row().children(["T2", "T3", "T4", "T5", "T6", "T7", "CN"].map(|day| {
            view().w(percentage(1.0 / 7.0)).items_center().child(ui::hint(day))
        })))
        .child(dynamic(move || {
            let cells = cells(month.get()).into_iter().map(|day| {
                let cell = view().w(percentage(1.0 / 7.0)).h(px(44.0));
                match day {
                    Some(day) => cell.child(day_button(day, today, go.clone())).into_element(),
                    None => cell.into_element(),
                }
            });
            view().flex_row().flex_wrap().children(cells.collect::<Vec<_>>()).into_element()
        }))
        .child(ui::error_line(error))
}

/// The days of a month, after the empty places of its first week.
fn cells(month: NaiveDate) -> Vec<Option<NaiveDate>> {
    let empty = month.weekday().num_days_from_monday() as usize;
    let days = month.iter_days().take_while(|day| day.month() == month.month());
    std::iter::repeat_n(None, empty).chain(days.map(Some)).collect()
}

fn day_button(day: NaiveDate, today: NaiveDate, go: impl Fn(NaiveDate) + 'static) -> impl IntoElement {
    let to_come = day > today;
    button()
        .disabled(to_come)
        .accessibility_label(day.format(tr!("Đến ngày %-d/%-m/%Y")).to_string())
        .on_press(move || go(day))
        .flex_1()
        .items_center()
        .justify_center()
        .rounded(px(22.0))
        .bg(move || if day == today { theme().accent } else { AdaptiveColor::TRANSPARENT })
        .active(|s| s.opacity(0.5))
        .child(
            text(day.day().to_string())
                .text_size(px(16.0))
                .text_color(move || if to_come { theme().muted_foreground } else { theme().foreground }),
        )
}

/// The messages that hold `query`, in one conversation or all.
pub(super) fn messages(query: Signal<String>, conversation: Option<String>) -> impl IntoElement {
    let found = signal(None::<Vec<Hit>>);
    let error = signal(None::<&'static str>);
    let everywhere = conversation.is_none();

    let wanted = computed(move || query.with(|q| q.trim().to_owned()));
    // A rerun cancels the search before it.
    effect(move || {
        let wanted = wanted.get();
        found.set(None);
        error.set(None);
        if wanted.chars().count() < 2 {
            return;
        }
        let conversation = conversation.clone();
        spawn(async move {
            timer(Duration::from_millis(300)).await;
            let result = async {
                db::search_messages(&session::token().await?, &wanted, conversation.as_deref()).await
            }
            .await;
            match result {
                Ok(hits) => found.set(Some(hits)),
                Err(problem) => error.set(Some(problem.message())),
            }
        });
    });

    view()
        .gap_3()
        .child(ui::error_line(error))
        .child(when(
            move || found.with(|f| f.as_ref().is_some_and(Vec::is_empty)),
            || ui::hint(tr!("Không tìm thấy tin nhắn nào.")),
        ))
        .child(each(
            move || {
                let mut found = found.get().unwrap_or_default();
                // One in the chat itself is behind the PIN already.
                found.retain(|hit| !everywhere || !hidden::has(&hit.conversation_id));
                found
            },
            |hit: &Hit| hit.id.clone(),
            move |hit, _| result(hit.get_untracked(), everywhere),
        ))
}

pub(super) fn result(hit: Hit, everywhere: bool) -> impl IntoElement {
    let nickname = untracked(|| people::nickname(&hit.sender_id));
    let sender = if hit.sender_id == session::user_id() { tr!("Bạn") } else { nickname.as_ref().unwrap_or(&hit.sender_name) };
    let place = everywhere
        .then(|| untracked(|| chat::conversation(&hit.conversation_id)))
        .flatten()
        .filter(|c| c.is_group || hit.sender_id == session::user_id())
        .map(|c| format!("{sender} · {}", c.title));
    let title = place.unwrap_or_else(|| sender.to_owned());
    let when = ui::short_time(&hit.created_at);
    let body = in_line(&hit.body).replace('\n', " ");
    let (name, id) = (nickname.clone().unwrap_or_else(|| hit.sender_name.clone()), hit.sender_id.clone());
    let jump = Jump { conversation: hit.conversation_id, id: hit.id, seq: hit.seq };
    button()
        .flex_row()
        .items_center()
        .gap_3()
        .py_1()
        .active(|s| s.opacity(0.6))
        .on_press(move || {
            dismiss_keyboard();
            chat::show(Some(jump.clone()));
            nav::open_room(&jump.conversation);
        })
        .child(ui::avatar(move || name.clone(), move || Some(id.clone())))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .gap(px(3.0))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(
                            text(title)
                                .flex_1()
                                .number_of_lines(1)
                                .text_size(px(16.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().foreground),
                        )
                        .child(ui::hint(when)),
                )
                .child(ui::hint(body).number_of_lines(2)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_month_begins_under_its_first_weekday() {
        let month = |year, month| cells(NaiveDate::from_ymd_opt(year, month, 1).unwrap());
        // 1 February 2027 is a Monday, 1 August 2027 a Sunday.
        assert_eq!((month(2027, 2).len(), month(2027, 2)[0].is_some()), (28, true));
        assert_eq!(month(2027, 8).iter().take_while(|day| day.is_none()).count(), 6);
        assert_eq!(month(2027, 8).len(), 37);
    }
}
