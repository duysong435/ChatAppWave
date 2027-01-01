//! Writing a message for later. In the user's chat with themselves it is a
//! reminder.

use chrono::{DateTime, Datelike, Days, Local, NaiveDate, NaiveTime, TimeDelta, Timelike, Utc};
use nsh_base::{button, theme};
use nsh_core::{element::NavPage, prelude::*};

use crate::{
    chat, icons,
    language,
    nav,
    supabase::db::Scheduled,
    ui,
};

/// How many days there are to choose from.
const DAYS: u64 = 30;
/// Minutes go by this much.
const STEP: u32 = 5;
/// How often it can be sent again, as the server knows it.
const REPEATS: [(Option<&str>, &str); 5] = [
    (None, "Không lặp"),
    (Some("day"), "Hằng ngày"),
    (Some("week"), "Hằng tuần"),
    (Some("month"), "Hằng tháng"),
    (Some("year"), "Hằng năm"),
];

const WEEKDAYS: [&str; 7] = ["CN", "T2", "T3", "T4", "T5", "T6", "T7"];

/// A moment as the page's controls have it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Moment {
    day: NaiveDate,
    hour: u32,
    minute: u32,
}

impl Moment {
    /// The next one the controls can show, from `at` on.
    fn from(at: DateTime<Local>) -> Self {
        let past = at.minute() % STEP;
        let at = if past == 0 { at } else { at + TimeDelta::minutes(i64::from(STEP - past)) };
        Self { day: at.date_naive(), hour: at.hour(), minute: at.minute() }
    }

    fn at(day: NaiveDate, hour: u32) -> Self {
        Self { day, hour, minute: 0 }
    }

    fn time(self) -> Option<DateTime<Utc>> {
        let time = NaiveTime::from_hms_opt(self.hour, self.minute, 0)?;
        self.day.and_time(time).and_local_timezone(Local).earliest().map(|at| at.to_utc())
    }

    fn label(self, today: NaiveDate) -> String {
        format!("{:02}:{:02}, {}", self.hour, self.minute, in_words(self.day, today))
    }
}

/// "Hôm nay", "Ngày mai", "T4 31/12".
fn day_label(day: NaiveDate, today: NaiveDate) -> String {
    match (day - today).num_days() {
        0 => tr!("Hôm nay").to_owned(),
        1 => tr!("Ngày mai").to_owned(),
        _ => {
            let name = WEEKDAYS[day.weekday().num_days_from_sunday() as usize];
            format!("{} {}", tr!(name), day.format(language::either("%d/%m", "%-d %b")))
        }
    }
}

/// As [`day_label`], in the middle of a sentence: days and months are names in
/// English.
fn in_words(day: NaiveDate, today: NaiveDate) -> String {
    let label = day_label(day, today);
    if language::is_english() && (day - today).num_days() > 1 { label } else { label.to_lowercase() }
}

pub(crate) fn schedule(conversation: String, begun: Option<String>) -> NavPage {
    let reminds = untracked(|| chat::conversation(&conversation)).is_some_and(|c| c.is_saved);
    let title = if reminds { tr!("Nhắc hẹn") } else { tr!("Hẹn giờ gửi") };
    let id = SharedString::from(conversation);
    let now = Local::now();
    let today = now.date_naive();
    let words = signal(begun.unwrap_or_else(|| untracked(|| chat::draft(&id))));
    let moment = signal(Moment::from(now + TimeDelta::hours(1)));
    let repeats = signal(None::<&'static str>);
    let busy = signal(false);
    let error = signal(None::<&'static str>);
    {
        let id = id.clone();
        ui::attempt(busy, error, async move { chat::refresh_scheduled(&id).await });
    }
    let submit = {
        let id = id.clone();
        move || {
            dismiss_keyboard();
            let Some(at) = moment.get_untracked().time().filter(|at| *at > Utc::now()) else {
                error.set(Some(tr!("Giờ này đã qua. Chọn giờ khác.")));
                return;
            };
            let id = id.clone();
            ui::attempt(busy, error, async move {
                let body = words.get_untracked();
                chat::schedule(&id, &body, at, repeats.get_untracked()).await?;
                let _ = words.try_set(String::new());
                let _ = repeats.try_set(None);
                // What was being written there is on its way.
                if untracked(|| chat::draft(&id)).trim() == body.trim() {
                    chat::keep_draft(&id, "");
                }
                Ok(())
            });
        }
    };
    let waiting = {
        let id = id.clone();
        computed(move || chat::scheduled(&id))
    };
    let preset = move |label: &'static str, to: Moment| {
        ui::chip(label, move || moment.get() == to, move || moment.set(to))
    };
    let tomorrow = today + Days::new(1);
    let presets = view()
        .flex_row()
        .flex_wrap()
        .gap_2()
        .child(preset(tr!("Sau 1 giờ"), Moment::from(now + TimeDelta::hours(1))))
        .child((now.hour() < 20).then(|| preset(tr!("Tối nay 20:00"), Moment::at(today, 20))))
        .child(preset(tr!("Sáng mai 8:00"), Moment::at(tomorrow, 8)));
    let days = (0..DAYS).map(|after| {
        let day = today + Days::new(after);
        ui::chip(
            day_label(day, today),
            move || moment.with(|moment| moment.day == day),
            move || moment.update(|moment| moment.day = day),
        )
    });
    let often = REPEATS.map(|(how, label)| {
        ui::chip(tr!(label), move || repeats.get() == how, move || repeats.set(how))
    });
    ui::titled_page(title).child(ui::scroll_body(
        view()
            .child(
                ui::field(if reminds { tr!("Nhắc tôi về…") } else { tr!("Nội dung tin nhắn") }, words)
                    .multiline(true)
                    .max_length(4000_u32)
                    .max_h(px(160.0)),
            )
            .child(ui::section(tr!("Lúc nào")))
            .child(presets)
            .child(
                scroll()
                    .horizontal()
                    .mx(px(-16.0))
                    .child(view().flex_row().gap_2().px_4().children(days)),
            )
            .child(
                view()
                    .flex_row()
                    .justify_center()
                    .items_center()
                    .gap_4()
                    .child(stepper(tr!("giờ"), move || moment.with(|m| m.hour), move |up| {
                        moment.update(|m| m.hour = turned(m.hour, 1, 24, up));
                    }))
                    .child(text(":").text_size(px(28.0)).text_color(move || theme().foreground))
                    .child(stepper(tr!("phút"), move || moment.with(|m| m.minute), move |up| {
                        moment.update(|m| m.minute = turned(m.minute, STEP, 60, up));
                    })),
            )
            .child(ui::section(tr!("Lặp lại")))
            .child(view().flex_row().flex_wrap().gap_2().children(often))
            .child(ui::error_line(error))
            .child(ui::primary_button(
                move || {
                    let when = moment.get().label(today);
                    if reminds { tr!("Nhắc lúc {when}", when) } else { tr!("Gửi lúc {when}", when) }
                },
                move || !busy.get() && words.with(|words| !words.trim().is_empty()),
                submit,
            ))
            .child(when(
                move || waiting.with(|waiting| !waiting.is_empty()),
                move || ui::section(move || tr!("Đang chờ ({0})", waiting.with(Vec::len))),
            ))
            .child(each(
                move || waiting.get(),
                |one: &Scheduled| (one.id.clone(), one.failed),
                move |one, _| waiting_row(id.clone(), one.get_untracked(), reminds, busy, error),
            )),
    ))
}

/// One step on or back, around the clock.
fn turned(value: u32, step: u32, end: u32, up: bool) -> u32 {
    if up { (value + step) % end } else { (value + end - step) % end }
}

fn stepper(
    of: &'static str,
    value: impl Fn() -> u32 + 'static,
    turn: impl Fn(bool) + Copy + 'static,
) -> impl IntoElement {
    let round = |icon: &'static str, label: String, up: bool| {
        button()
            .on_press(move || turn(up))
            .accessibility_label(label)
            .size(px(40.0))
            .rounded(px(20.0))
            .items_center()
            .justify_center()
            .bg(move || theme().muted)
            .active(|s| s.opacity(0.6))
            .child(ui::icon(icon, 20.0).text_color(move || theme().primary))
    };
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .child(round(icons::MINUS, tr!("Bớt {of}", of), false))
        .child(
            text(move || format!("{:02}", value()))
                .w(px(44.0))
                .text_center()
                .text_size(px(28.0))
                .text_color(move || theme().foreground),
        )
        .child(round(icons::PLUS, tr!("Thêm {of}", of), true))
}

fn waiting_row(
    conversation: SharedString,
    one: Scheduled,
    reminds: bool,
    busy: Signal<bool>,
    error: Signal<Option<&'static str>>,
) -> impl IntoElement {
    let when = if one.failed {
        tr!("Không gửi được. Có thể bạn không còn quyền nhắn ở đây.").to_owned()
    } else {
        let often = REPEATS.iter().find(|(how, _)| how.is_some() && one.repeats.as_deref() == *how);
        untracked(|| at_label(&one.send_at)) + &often.map(|(_, label)| format!(" · {}", tr!(*label))).unwrap_or_default()
    };
    // Sent now, one that repeats would be gone afterwards.
    let once = one.repeats.is_none();
    let cancel = {
        let (conversation, id) = (conversation.clone(), one.id.clone());
        move || {
            let (conversation, id) = (conversation.clone(), id.clone());
            ui::attempt(busy, error, async move { chat::cancel_scheduled(&conversation, &id).await });
        }
    };
    let body = one.body.clone();
    let send = move || {
        let (conversation, id, body) = (conversation.clone(), one.id.clone(), one.body.clone());
        ui::attempt(busy, error, async move {
            // Out of the way first: it must not go twice.
            chat::cancel_scheduled(&conversation, &id).await?;
            chat::send(&conversation, &body, None);
            nav::pop();
            Ok(())
        });
    };
    view()
        .py_2()
        .child(
            text(body)
                .number_of_lines(3)
                .text_size(px(16.0))
                .text_color(move || theme().foreground),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(ui::hint(when).flex_1())
                .child((!reminds && once).then(|| ui::text_button(tr!("Gửi ngay"), send)))
                .child(ui::text_button(tr!("Hủy"), cancel)),
        )
}

/// "08:00, ngày mai".
fn at_label(timestamp: &str) -> String {
    DateTime::parse_from_rfc3339(timestamp).map_or_else(
        |_| String::new(),
        |at| {
            let at = at.with_timezone(&Local);
            let day = in_words(at.date_naive(), Local::now().date_naive());
            format!("{}, {day}", at.format("%H:%M"))
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_goes_around() {
        assert_eq!((turned(23, 1, 24, true), turned(0, 1, 24, false)), (0, 23));
        assert_eq!((turned(55, STEP, 60, true), turned(0, STEP, 60, false)), (0, 55));
    }

    #[test]
    fn a_day_has_a_short_name() {
        let day = |d| NaiveDate::from_ymd_opt(2026, 12, d).unwrap();
        assert_eq!(day_label(day(29), day(29)), "Hôm nay");
        assert_eq!(day_label(day(30), day(29)), "Ngày mai");
        assert_eq!(day_label(day(31), day(29)), "T5 31/12");
    }
}
