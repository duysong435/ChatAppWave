//! The conversations, latest first, and a field that searches them.

use nsh_base::{alert_dialog, theme};
use nsh_core::prelude::*;

use super::{clear, search, snaps, strangers};
use crate::{
    chat::{self, cards::in_line},
    chat_head, hidden, icons, labels,
    language,
    nav::{self, Route},
    quiet, session,
    supabase::{ApiError, db::Conversation, strangers::Request},
    ui,
};

/// Which conversations the list shows. Those that strangers began are on a page
/// of their own.
#[derive(Clone, Debug, PartialEq)]
enum Filter {
    All,
    Unread,
    Groups,
    /// Those put away, which the others leave out.
    Archived,
    /// Those with the label of this id.
    Labelled(String),
}

impl Filter {
    fn takes(&self, of: &Conversation) -> bool {
        if of.request == Some(Request::Received) || of.is_cleared() {
            return false;
        }
        match self {
            Self::All => !of.archived,
            Self::Unread => !of.archived && (of.unread > 0 || labels::unread(&of.id)),
            Self::Groups => !of.archived && of.is_group,
            Self::Archived => of.archived,
            Self::Labelled(id) => labels::find(id).is_some_and(|label| label.chats.contains(&of.id)),
        }
    }
}

/// All of them, the hidden ones too.
pub(super) fn every() -> impl Iterator<Item = Conversation> {
    (0..chat::conversation_count()).filter_map(chat::conversation_at)
}

/// Those that are for everybody to see who holds the phone.
pub(super) fn listed() -> impl Iterator<Item = Conversation> {
    every().filter(|of| !hidden::has(&of.id))
}

pub(crate) fn chats() -> impl IntoElement {
    let error = signal(None::<&'static str>);
    // Of what was done with one conversation.
    let problem = signal(None::<&'static str>);
    let filter = signal(Filter::All);
    let shown = computed(move || {
        let filter = filter.get();
        listed().filter(|of| filter.takes(of)).map(|of| of.id).collect::<Vec<_>>()
    });
    let archived = computed(|| listed().any(|of| Filter::Archived.takes(&of)));
    // The last one came back: its list is no more.
    effect(move || {
        if !archived.get() && filter.get_untracked() == Filter::Archived {
            filter.set(Filter::All);
        }
    });
    effect(move || {
        if let Filter::Labelled(id) = filter.get()
            && labels::find(&id).is_none()
        {
            filter.set(Filter::All);
        }
    });
    let chip = move |label: &'static str, by: Filter| {
        let to = by.clone();
        ui::chip(label, move || filter.get() == by, move || filter.set(to.clone()))
    };
    let load = move || {
        error.set(None);
        spawn(async move {
            if let Err(problem) = chat::refresh_conversations().await {
                error.set(Some(problem.message()));
            }
        });
    };
    load();
    let query = signal(String::new());
    let searching = computed(move || query.with(|query| !query.trim().is_empty()));
    view()
        .flex_1()
        .child(view().px_4().pt_2().pb_2().child(ui::search_field(tr!("Tìm kiếm"), query)))
        .child(when(
            move || !searching.get() && chat::conversation_count() > 0,
            move || {
                let chips = view()
                    .flex_row()
                    .gap_2()
                    .px_4()
                    .pb_2()
                    .child(chip(tr!("Tất cả"), Filter::All))
                    .child(chip(tr!("Chưa đọc"), Filter::Unread))
                    .child(chip(tr!("Nhóm"), Filter::Groups))
                    .child(each(
                        labels::all,
                        // The name is part of it: a chip never changes its own.
                        |label| (label.id.clone(), label.name.clone()),
                        move |label, _| {
                            let label = label.get_untracked();
                            let (by, to) = (Filter::Labelled(label.id.clone()), Filter::Labelled(label.id));
                            ui::chip(label.name, move || filter.get() == by, move || filter.set(to.clone()))
                        },
                    ))
                    .child(when(archived, move || chip(tr!("Lưu trữ"), Filter::Archived)))
                    .child(when(
                        || !labels::all().is_empty(),
                        || ui::icon_button(icons::TAG_FILL, tr!("Sửa nhãn"), || nav::push(Route::Labels(None))),
                    ));
                scroll().horizontal().flex_grow(0.0).child(chips)
            },
        ))
        .child(view().px_4().child(ui::error_line(problem)))
        // Kept while results show, so the list stays where it was.
        .child(
            list(move || shown.with(Vec::len), move |at| {
                let id = move || shown.with(|shown| shown.get(at.index()).cloned());
                let ends = move || (at.index() == 0, at.index() + 1 == shown.with(Vec::len));
                row(computed(move || chat::conversation(&id()?)), ends, problem)
            })
                .keys(move || shown.get())
                .estimated_item_size(px(75.0))
                .header(strangers::entry(move || filter.get() == Filter::All))
                .empty(empty(error, load))
                .flex_1()
                .style_when(move || searching.get(), |s| s.hidden()),
        )
        .child(when(move || !searching.get(), snaps::beside_chats))
        .child(when(searching, move || results(query, problem)))
}

/// The conversations whose name holds `query`, then the messages that do.
fn results(query: Signal<String>, problem: Signal<Option<&'static str>>) -> impl IntoElement {
    // Android's back button ends the search first.
    on_back_press(move || {
        let here = untracked(nav::routes).is_empty();
        if here {
            dismiss_keyboard();
            query.set(String::new());
        }
        here
    });
    let named = computed(move || {
        let wanted = query.with(|query| plain(query.trim()));
        listed()
            .filter(|conversation| plain(&conversation.title).contains(&wanted))
            .map(|conversation| conversation.id)
            .collect::<Vec<_>>()
    });
    ui::tab_body(
        view()
            .child(when(
                move || named.with(|named| !named.is_empty()),
                move || {
                    view().child(ui::section(tr!("Cuộc trò chuyện"))).child(
                        // The rows have the margins of the page themselves.
                        view().mx(px(-16.0)).child(each(
                            move || named.get(),
                            String::clone,
                            move |id: ReadSignal<String>, at| {
                                let ends = move || (at.get() == 0, at.get() + 1 == named.with(Vec::len));
                                row(computed(move || chat::conversation(&id.get())), ends, problem)
                            },
                        )),
                    )
                },
            ))
            .child(when(
                move || query.with(|query| query.trim().chars().count() > 1),
                || ui::section(tr!("Tin nhắn")),
            ))
            .child(search::messages(query, None)),
    )
}

/// In small letters and without marks, so that "da nang" finds "Đà Nẵng".
pub(crate) fn plain(text: &str) -> String {
    const LETTERS: [(char, &str); 7] = [
        ('a', "àáảãạăằắẳẵặâầấẩẫậ"),
        ('d', "đ"),
        ('e', "èéẻẽẹêềếểễệ"),
        ('i', "ìíỉĩị"),
        ('o', "òóỏõọôồốổỗộơờớởỡợ"),
        ('u', "ùúủũụưừứửữự"),
        ('y', "ỳýỷỹỵ"),
    ];
    text.to_lowercase()
        .chars()
        // Marks that some keyboards write apart from their letter.
        .filter(|letter| !('\u{300}'..='\u{36f}').contains(letter))
        .map(|letter| {
            LETTERS.iter().find(|(_, marked)| marked.contains(letter)).map_or(letter, |(plain, _)| *plain)
        })
        .collect()
}

fn empty(error: Signal<Option<&'static str>>, load: impl Fn() + Copy + 'static) -> impl IntoElement {
    view()
        .p_8()
        .gap_2()
        .items_center()
        .child(when(
            || chat::loaded() && chat::conversation_count() == 0,
            || {
                view()
                    .size(px(96.0))
                    .mb_2()
                    .rounded(px(48.0))
                    .items_center()
                    .justify_center()
                    .bg(move || theme().accent)
                    .child(ui::icon(icons::CHAT_CIRCLE_DOTS_FILL, 48.0).text_color(move || theme().primary))
            },
        ))
        .child(ui::hint(move || match (chat::loaded(), error.get()) {
            (true, _) if chat::conversation_count() > 0 => tr!("Không có cuộc trò chuyện nào ở đây."),
            (true, _) => tr!("Chưa có cuộc trò chuyện nào. Vào tab Bạn bè để tìm người quen."),
            (false, Some(problem)) => problem,
            (false, None) => tr!("Đang tải…"),
        }).text_center())
        .child(when(
            move || !chat::loaded() && error.get().is_some(),
            move || ui::text_button(tr!("Thử lại"), load),
        ))
}

/// What can be done with a conversation, after a long press.
async fn manage(of: Conversation) -> Result<(), ApiError> {
    if of.request == Some(Request::Received) {
        return strangers::answer(of).await;
    }
    let mut sheet = alert_dialog().title(of.title.clone()).action_sheet();
    if !of.archived {
        sheet = sheet.action("pin", if of.pinned { tr!("Bỏ ghim") } else { tr!("Ghim lên đầu") });
    }
    let unread = of.unread > 0 || untracked(|| labels::unread(&of.id));
    sheet = sheet.action("read", if unread { tr!("Đánh dấu đã đọc") } else { tr!("Đánh dấu chưa đọc") });
    if chat_head::can_open(&of) {
        sheet = sheet.action("bubble", tr!("Mở bong bóng chat"));
    }
    sheet = sheet.action("label", tr!("Gắn nhãn"));
    let hidden = untracked(|| hidden::has(&of.id));
    sheet = sheet.action("hide", if hidden { tr!("Bỏ ẩn") } else { tr!("Ẩn trò chuyện") });
    // Nobody else writes there.
    if !of.is_saved {
        sheet = sheet.action("mute", if of.muted { tr!("Bật thông báo") } else { tr!("Tắt thông báo") });
    }
    sheet = sheet.action("archive", if of.archived { tr!("Bỏ lưu trữ") } else { language::either("Lưu trữ", "Archive") });
    if clear::can_clear(&of) {
        sheet = sheet.destructive("clear", tr!("Xóa cuộc trò chuyện"));
    }
    let answer = sheet.cancel("cancel", tr!("Hủy")).show().await.ok().and_then(|answer| answer.action);
    match answer.as_deref() {
        Some("pin") => chat::mark(&of.id, !of.pinned, false).await,
        Some("archive") => chat::mark(&of.id, false, !of.archived).await,
        // The server knows which message is the last.
        Some("read") if !unread => labels::mark_unread(&of.id, true).await,
        Some("bubble") => {
            float(&of).await;
            Ok(())
        }
        Some("hide") if !hidden && !untracked(hidden::has_pin) => {
            nav::push(Route::HideFirst(of.id));
            Ok(())
        }
        Some("hide") => hidden::hide(&of.id, !hidden).await,
        Some("label") => {
            nav::push(Route::Labels(Some(of.id)));
            Ok(())
        }
        Some("read") => chat::mark_read(&of.id, i64::MAX).await,
        Some("clear") => clear::clear(of).await,
        Some("mute") => match if of.muted { Some(Some(0)) } else { quiet::ask().await } {
            Some(minutes) => quiet::set(Some(&of.id), minutes).await,
            None => Ok(()),
        },
        _ => Ok(()),
    }
}

/// Opens the bubble of a conversation, or says where the user can allow it.
async fn float(of: &Conversation) {
    if chat_head::open(of, preview(of)).await {
        return;
    }
    let answer = alert_dialog()
        .title(tr!("Android đang chặn bong bóng này"))
        .description(tr!("Trong cài đặt, cho phép Wave hiện thông báo và bong bóng của mọi cuộc trò chuyện, rồi thử lại."))
        .cancel("cancel", tr!("Hủy"))
        .action("settings", tr!("Mở cài đặt"))
        .show()
        .await;
    if answer.is_ok_and(|answer| answer.action.as_deref() == Some("settings")) {
        chat_head::open_settings();
    }
}

/// The outer corners of the list, and those between two rows.
const OUTER: f32 = 28.0;
const INNER: f32 = 8.0;

/// `ends`: whether it is the first row, and the last. Together the rows look
/// like one card, cut where one ends and the next begins.
pub(super) fn row(
    conversation: Memo<Option<Conversation>>,
    ends: impl Fn() -> (bool, bool) + 'static,
    problem: Signal<Option<&'static str>>,
) -> impl IntoElement {
    let busy = signal(false);
    let pinned = move || conversation.with(|c| c.as_ref().is_some_and(|c| c.pinned));
    let secret = move || conversation.with(|c| c.as_ref().is_some_and(|c| crate::secret::is(&c.id)));
    let draft = computed(move || {
        conversation.with(|c| c.as_ref().filter(|c| c.unread == 0).map(|c| chat::draft(&c.id)).unwrap_or_default())
    });
    let unread = move || conversation.with(|c| c.as_ref().map_or(0, |c| c.unread));
    let name = move || {
        conversation.with(|c| c.as_ref().map(|c| c.title.clone()).unwrap_or_default())
    };
    let marked = computed(move || conversation.with(|c| c.as_ref().is_some_and(|c| labels::unread(&c.id))));
    let labelled = move || conversation.with(|c| c.as_ref().map(|c| labels::of(&c.id)).unwrap_or_default());
    let mentioned = move || conversation.with(|c| c.as_ref().is_some_and(|c| c.mentioned));
    let muted = move || conversation.with(|c| c.as_ref().is_some_and(|c| c.muted));
    let typing = computed(move || {
        conversation.with(|c| c.as_ref().map(|c| chat::typing(&c.id)).unwrap_or_default())
    });
    let ends = computed(ends);
    let top = move || px(if ends.get().0 { OUTER } else { INNER });
    let bottom = move || px(if ends.get().1 { OUTER } else { INNER });
    let color = move || if (unread() > 0 || marked.get()) && !muted() { ui::unread() } else { theme().card };
    // Not a `button`, which knows no long press.
    let row = view()
        .role(AccessibilityRole::Button)
        .flex_row()
        .items_center()
        .gap_3()
        .px(px(14.0))
        .py(px(10.0))
        .rounded_tl(top)
        .rounded_tr(top)
        .rounded_bl(bottom)
        .rounded_br(bottom)
        .bg(color)
        .on_long_press(move || {
            if let Some(of) = conversation.get_untracked() {
                dismiss_keyboard();
                haptic(Haptic::Impact(HapticImpact::Medium));
                ui::attempt(busy, problem, manage(of));
            }
        })
        .active(|s| s.bg(move || theme().muted))
        .on_press(move || {
            if let Some(conversation) = conversation.get_untracked() {
                dismiss_keyboard();
                nav::push(Route::Room(conversation.id));
            }
        })
        .child(ui::conversation_avatar(name, conversation, color))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .gap(px(3.0))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_1()
                        .child(
                            text(name)
                                .number_of_lines(1)
                                .flex_shrink(1.0)
                                .text_size(px(16.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().foreground),
                        )
                        .child(when(secret, || super::secret::mark(14.0)))
                        .child(each(
                            labelled,
                            |label| (label.id.clone(), label.name.clone(), label.color),
                            |label, _| {
                                let label = label.get_untracked();
                                view().label(tr!("Nhãn {0}", label.name)).child(
                                    ui::icon(icons::TAG_FILL, 14.0).text_color(move || ui::tone_ink(label.color)),
                                )
                            },
                        ))
                        .child(when(muted, || {
                            view().label(tr!("Đã tắt thông báo")).child(
                                ui::icon(icons::BELL_SLASH, 15.0).text_color(move || theme().muted_foreground),
                            )
                        })),
                )
                .child(
                    ui::hint(move || match typing.get() {
                        typing if !typing.is_empty() => typing,
                        _ if draft.with(|draft| !draft.is_empty()) => {
                            tr!("Bản nháp: {0}", draft.get().replace('\n', " "))
                        }
                        _ => conversation.with(|c| c.as_ref().map(preview).unwrap_or_default()),
                    })
                    .number_of_lines(1)
                    .text_size(px(14.5))
                    .style_when(move || unread() > 0, |s| s.font_weight(FontWeight::MEDIUM))
                    .text_color(move || match (typing.with(String::is_empty), unread() > 0) {
                        (false, _) => theme().primary,
                        (_, true) => theme().foreground,
                        _ => theme().muted_foreground,
                    }),
                ),
        )
        .child(
            view()
                .flex_shrink_0()
                .items_end()
                .gap(px(5.0))
                .child(
                    ui::hint(move || {
                        conversation.with(|c| c.as_ref().map(|c| ui::short_time(&c.last_at)).unwrap_or_default())
                    })
                    .text_color(move || {
                        if unread() > 0 && !muted() { theme().primary } else { theme().muted_foreground }
                    }),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .min_h(px(20.0))
                        .gap_1()
                        .child(when(pinned, || {
                            view().label(tr!("Đã ghim")).child(
                                ui::icon(icons::PUSH_PIN_FILL, 16.0).text_color(move || theme().muted_foreground),
                            )
                        }))
                        .child(when(mentioned, || {
                            view().label(tr!("Có người nhắc đến bạn")).child(badge("@", prominent))
                        }))
                        .child(when(move || unread() > 0, move || unread_badge(unread, muted)))
                        .child(when(move || unread() == 0 && marked.get(), move || {
                            view().label(tr!("Chưa đọc")).size(px(14.0)).rounded(px(7.0)).bg(move || {
                                if muted() { ui::quiet().0 } else { theme().primary }
                            })
                        })),
                ),
        );
    view()
        .px_3()
        .pt(move || px(if ends.get().0 { 4.0 } else { 3.0 }))
        .pb(move || px(if ends.get().1 { 20.0 } else { 0.0 }))
        .child(row)
}

fn unread_badge(
    unread: impl Fn() -> i64 + 'static,
    muted: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    let count = move || match unread() {
        count @ ..100 => count.to_string(),
        _ => "99+".to_owned(),
    };
    badge(count, move || if muted() { ui::quiet() } else { prominent() })
}

/// The colors of a badge that asks to be seen.
fn prominent() -> (AdaptiveColor, AdaptiveColor) {
    (theme().primary, theme().primary_foreground)
}

/// `colors`: its own, and that of what is written on it.
fn badge(
    label: impl IntoReactive<SharedString>,
    colors: impl Fn() -> (AdaptiveColor, AdaptiveColor) + Copy + 'static,
) -> impl IntoElement {
    view().min_w(px(21.0)).h(px(21.0)).items_center().justify_center().px(px(6.0)).rounded(px(10.5)).bg(move || colors().0).child(
        text(label)
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(move || colors().1),
    )
}

/// The last message in one line, with who sent it where that is not clear.
fn preview(conversation: &Conversation) -> String {
    if let Some(words) = clear::preview(conversation) {
        return words.to_owned();
    }
    let Some(body) = &conversation.last_body else {
        return tr!("Chưa có tin nhắn").to_owned();
    };
    let body = if conversation.last_deleted { tr!("Tin nhắn đã thu hồi") } else { &if conversation.last_event { language::event(body) } else { in_line(body) } };
    let mine = conversation.last_sender_id == Some(session::user_id());
    match &conversation.last_sender_name {
        _ if conversation.last_event && mine => tr!("Bạn {body}", body),
        Some(name) if conversation.last_event => format!("{name} {body}"),
        _ if conversation.is_saved => body.to_owned(),
        _ if mine => tr!("Bạn: {body}", body),
        Some(name) if conversation.is_group => format!("{name}: {body}"),
        _ => body.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::plain;

    #[test]
    fn names_are_found_without_marks() {
        assert_eq!(plain("Đà NẴNG Ưu Ỹ"), "da nang uu y");
        assert_eq!(plain("e\u{302}\u{301}m"), "em");
    }
}
