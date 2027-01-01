//! A poll in its bubble: pressing an option chooses it, or takes it back.

use std::time::Duration;

use chrono::{DateTime, Local};
use nsh_core::prelude::*;

use crate::{
    chat::{self, Message},
    icons,
    language,
    ui::{self, ink},
};

/// What the bubble shows; made again when somebody votes.
#[derive(Clone, Debug, PartialEq)]
struct Shown {
    id: String,
    question: String,
    /// The text, how many chose it, and whether the user did.
    options: Vec<(String, usize, bool)>,
    voters: usize,
    multiple: bool,
    /// Whether the user may vote: not before the server has it, and once in a
    /// quiz.
    open: bool,
    closed: bool,
    hidden: bool,
    until: Option<i64>,
    quiz: bool,
    /// The right option, once the user may know.
    answer: Option<usize>,
}

/// An option as it shows.
struct Line {
    label: String,
    count: usize,
    chosen: bool,
    /// Whether the option is right; `None` while that is not told.
    right: Option<bool>,
    /// Not in a quiz before it is answered: it would help.
    counted: bool,
}

/// `over`: its time ran out while it was looked at.
fn shown(message: &Message, over: bool) -> Option<Shown> {
    let poll = message.poll.filter(|_| !message.recalled)?;
    let mine = message.chosen();
    let closed = over || poll.is_over();
    let mut lines = message.body.lines();
    let question = lines.next().unwrap_or_default().to_owned();
    let options = lines.enumerate().map(|(at, text)| {
        let count = message.votes.values().filter(|chosen| chosen.contains(&at)).count();
        (text.to_owned(), count, mine.contains(&at))
    });
    Some(Shown {
        id: message.id.clone(),
        question,
        options: options.collect(),
        voters: message.votes.len(),
        multiple: poll.multiple,
        open: message.seq.is_some() && !closed && !(poll.quiz && !mine.is_empty()),
        closed,
        hidden: poll.hidden,
        until: poll.until,
        quiz: poll.quiz,
        answer: poll.answer.filter(|_| poll.quiz),
    })
}

/// `hold`: what a long press on the bubble does; on an option it must not vote.
pub(super) fn content(
    conversation: SharedString,
    message: Memo<Option<Message>>,
    mine: Memo<bool>,
    hold: impl Fn() + Copy + 'static,
    error: Signal<Option<&'static str>>,
) -> impl IntoElement {
    // The cell's: a vote goes on when the bubble is made again.
    let cell = Owner::current();
    let over = signal(false);
    let until = message.with_untracked(|m| m.as_ref().and_then(|m| m.poll).and_then(|poll| poll.until));
    if let Some(left) = until.and_then(|until| u64::try_from(until - chrono::Utc::now().timestamp()).ok())
        && left < 86_400
    {
        spawn(async move {
            tokio::time::sleep(Duration::from_secs(left)).await;
            let _ = over.try_set(true);
        });
    }
    let poll = computed(move || message.with(|m| m.as_ref().and_then(|m| shown(m, over.get()))));
    dynamic(move || match poll.get() {
        None => view().into_element(),
        Some(poll) => {
            let vote = {
                let (conversation, id) = (conversation.clone(), poll.id.clone());
                move |option: usize| {
                    let (conversation, id) = (conversation.clone(), id.clone());
                    cell.run(|| {
                        spawn(async move {
                            if let Err(problem) = chat::vote(&conversation, &id, option).await {
                                let _ = error.try_set(Some(problem.message()));
                            }
                        });
                    });
                }
            };
            let state = state(&poll);
            let counted = !poll.quiz || poll.closed || poll.answer.is_some();
            let answer = poll.answer;
            let (open, voters) = (poll.open, poll.voters);
            let options = poll.options.into_iter().enumerate().map(|(at, option)| {
                let vote = vote.clone();
                let (label, count, chosen) = option;
                let right = answer.map(|answer| answer == at);
                let row = line(Line { label, count, chosen, right, counted }, voters, mine);
                if open {
                    row.role(AccessibilityRole::Button)
                        .on_press(move || vote(at))
                        .on_long_press(hold)
                        .active(|s| s.opacity(0.6))
                        .into_element()
                } else {
                    row.into_element()
                }
            });
            view()
                .w(px(250.0))
                .max_w_full()
                .gap_2()
                .child(
                    text(poll.question)
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(ink(mine)),
                )
                .children(options.collect::<Vec<_>>())
                .child(small(state, mine))
                .into_element()
        }
    })
}

/// How it stands, and what kind it is.
fn state(poll: &Shown) -> String {
    let mut notes = Vec::new();
    if poll.closed {
        notes.push(tr!("Đã kết thúc").to_owned());
    }
    if let Some(answer) = poll.answer
        && let Some((_, _, right)) = poll.options.get(answer)
        && poll.options.iter().any(|(_, _, chosen)| *chosen)
    {
        notes.push(if *right { tr!("Bạn trả lời đúng") } else { tr!("Bạn trả lời sai") }.to_owned());
    }
    notes.push(match poll.voters {
        0 if !poll.closed => tr!("Chưa ai chọn").to_owned(),
        voters => tr!("{voters} người đã chọn", voters),
    });
    if poll.quiz {
        notes.push(tr!("Đố vui").to_owned());
    }
    if poll.multiple {
        notes.push(tr!("Chọn nhiều đáp án").to_owned());
    }
    if poll.hidden {
        notes.push(tr!("Ẩn người chọn").to_owned());
    }
    if let Some(until) = poll.until.filter(|_| !poll.closed).and_then(|until| DateTime::from_timestamp(until, 0)) {
        notes.push(tr!("Đến {0}", until.with_timezone(&Local).format(language::either("%H:%M %d/%m", "%-d %b, %H:%M"))));
    }
    notes.join(" · ")
}

#[allow(clippy::cast_precision_loss)]
fn line(Line { label, count, chosen, right, counted }: Line, voters: usize, mine: Memo<bool>) -> View {
    let share = if voters == 0 || !counted { 0.0 } else { count as f32 / voters as f32 };
    let mut says = label.clone();
    if counted {
        says += &tr!(", {count} người chọn", count);
    }
    if right == Some(true) {
        says += tr!(", đáp án đúng");
    }
    if chosen {
        says += tr!(", bạn đã chọn");
    }
    let mark = match (right, chosen) {
        (Some(true), _) | (None, true) => icons::CHECK_CIRCLE_FILL,
        (Some(false), true) => icons::X,
        _ => icons::CIRCLE,
    };
    view()
        .label(SharedString::from(says))
        .py_1()
        .gap_1()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    ui::icon(mark, 20.0).text_color(ink(mine)),
                )
                .child(text(label).flex_1().text_size(px(15.0)).text_color(ink(mine)))
                .child(counted.then(|| small(count.to_string(), mine))),
        )
        .child(
            view().h(px(4.0)).rounded(px(2.0)).overflow_hidden().child(
                view()
                    .absolute()
                    .inset_0()
                    .opacity(0.2)
                    .bg(ink(mine)),
            )
            .child(view().h(px(4.0)).w(percentage(share)).rounded(px(2.0)).bg(ink(mine))),
        )
}

fn small(label: String, mine: Memo<bool>) -> Text {
    text(label).text_sm().opacity(0.75).text_color(ink(mine))
}
