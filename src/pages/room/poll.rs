//! A poll in its bubble: pressing an option chooses it, or takes it back.

use nsh_core::prelude::*;

use crate::{
    chat::{self, Message},
    icons, session,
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
    /// Whether votes are still taken; not before the server has it.
    open: bool,
    closed: bool,
}

fn shown(message: &Message) -> Option<Shown> {
    let poll = message.poll.filter(|_| !message.recalled)?;
    let me = session::user_id();
    let mut lines = message.body.lines();
    let question = lines.next().unwrap_or_default().to_owned();
    let options = lines.enumerate().map(|(at, text)| {
        let count = message.votes.values().filter(|chosen| chosen.contains(&at)).count();
        (text.to_owned(), count, message.votes.get(&me).is_some_and(|chosen| chosen.contains(&at)))
    });
    Some(Shown {
        id: message.id.clone(),
        question,
        options: options.collect(),
        voters: message.votes.len(),
        multiple: poll.multiple,
        open: message.seq.is_some() && !poll.closed,
        closed: poll.closed,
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
    let poll = computed(move || message.with(|m| m.as_ref().and_then(shown)));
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
            let state = match (poll.closed, poll.voters) {
                (true, voters) => format!("Đã kết thúc · {voters} người đã chọn"),
                (false, 0) => "Chưa ai chọn".to_owned(),
                (false, voters) => format!("{voters} người đã chọn"),
            };
            let (open, voters) = (poll.open, poll.voters);
            let options = poll.options.into_iter().enumerate().map(|(at, option)| {
                let vote = vote.clone();
                let row = line(option, voters, mine);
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
                .child(small(if poll.multiple { format!("{state} · Chọn nhiều đáp án") } else { state }, mine))
                .into_element()
        }
    })
}

#[allow(clippy::cast_precision_loss)]
fn line(
    (label, count, chosen): (String, usize, bool),
    voters: usize,
    mine: Memo<bool>,
) -> View {
    let share = if voters == 0 { 0.0 } else { count as f32 / voters as f32 };
    let says = format!("{label}, {count} người chọn{}", if chosen { ", bạn đã chọn" } else { "" });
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
                    ui::icon(if chosen { icons::CHECK_CIRCLE_FILL } else { icons::CIRCLE }, 20.0)
                        .text_color(ink(mine)),
                )
                .child(text(label).flex_1().text_size(px(15.0)).text_color(ink(mine)))
                .child(small(count.to_string(), mine)),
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
