//! The tabs under every other page: conversations, posts, friends,
//! the account.

use nsh_base::{tab, tabs, theme};
use nsh_core::{
    element::NavPage,
    geometry::Axis,
    prelude::*,
};

use super::{account, chats, chats::listed, edit_button, feed, friends};
use crate::{
    icons, labels,
    nav::{self, Route},
    people, snaps,
    supabase::strangers::Request,
    ui,
};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Tab {
    #[default]
    Chats,
    Feed,
    Friends,
    Account,
}

impl Tab {
    const ALL: [Self; 4] = [Self::Chats, Self::Feed, Self::Friends, Self::Account];

    fn label(self) -> &'static str {
        match self {
            Self::Chats => tr!("Trò chuyện"),
            Self::Feed => tr!("Bảng tin"),
            Self::Friends => tr!("Bạn bè"),
            Self::Account => tr!("Tài khoản"),
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Chats => "Wave",
            _ => self.label(),
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Chats => "tab-chats",
            Self::Feed => "tab-feed",
            Self::Friends => "tab-friends",
            Self::Account => "tab-account",
        }
    }

    /// Its icon, and the one while it shows.
    fn icons(self) -> (&'static str, &'static str) {
        match self {
            Self::Chats => (icons::CHAT_CIRCLE_DOTS, icons::CHAT_CIRCLE_DOTS_FILL),
            Self::Feed => (icons::NEWSPAPER, icons::NEWSPAPER_FILL),
            Self::Friends => (icons::USERS, icons::USERS_FILL),
            Self::Account => (icons::USER_CIRCLE, icons::USER_CIRCLE_FILL),
        }
    }

    /// What waits for the user in the tab.
    fn badge(self) -> Option<String> {
        let count = match self {
            Self::Chats => unread(),
            Self::Friends => i64::try_from(people::requests()).unwrap_or(i64::MAX),
            Self::Feed => i64::try_from(snaps::unseen()).unwrap_or(i64::MAX),
            Self::Account => 0,
        };
        match count {
            ..=0 => None,
            1..100 => Some(count.to_string()),
            _ => Some("99+".to_owned()),
        }
    }
}

/// The unread messages of the conversations neither muted nor put away, nor
/// begun by a stranger.
fn unread() -> i64 {
    listed()
        .filter(|conversation| {
            !conversation.muted && !conversation.archived && conversation.request != Some(Request::Received)
        })
        .map(|conversation| if labels::unread(&conversation.id) { conversation.unread.max(1) } else { conversation.unread })
        .sum()
}

/// Whoever signs in starts there.
pub(crate) fn first_tab() {
    global::<Tab>().set(Tab::Chats);
}

pub(crate) fn home() -> NavPage {
    // Outlasts the page, which another language makes again.
    let current = global::<Tab>();
    effect(move || {
        if nav::take_friends_asked() {
            select(current, Tab::Friends);
        }
    });
    let is = move |tab: Tab| move || current.get() == tab;
    let actions = move || view()
            .child(when(is(Tab::Chats), chat_actions))
            .child(when(is(Tab::Account), edit_button));

    ui::page()
        .title(move || current.get().title())
        // The system's has neither the size nor the font of this one.
        .header_visible(false)
        .child(
            view()
                .flex_1()
                .bg(move || theme().background)
                .pt_safe_area()
                .child(title(current).child(actions()))
                // Kept while another tab shows, so the list stays where it was.
                .child(
                    view()
                        .flex_1()
                        .style_when(move || current.get() != Tab::Chats, |s| s.hidden())
                        .child(chats()),
                )
                .child(when(is(Tab::Feed), move || {
                    back_to_chats(current);
                    feed()
                }))
                .child(when(is(Tab::Friends), move || {
                    back_to_chats(current);
                    friends()
                }))
                .child(when(is(Tab::Account), move || {
                    back_to_chats(current);
                    account()
                }))
                .child(bar(current)),
        )
}

/// Android's back button leaves the app from the conversations only.
fn back_to_chats(current: Signal<Tab>) {
    on_back_press(move || {
        let here = untracked(nav::routes).is_empty();
        if here {
            current.set(Tab::Chats);
        }
        here
    });
}

fn chat_actions() -> impl IntoElement {
    ui::title_button(icons::USERS_THREE_FILL, tr!("Tạo nhóm"), || nav::push(Route::PickFriends(None)))
}

fn select(current: Signal<Tab>, tab: Tab) {
    if current.get_untracked() != tab {
        dismiss_keyboard();
        current.set(tab);
    }
}

/// The name of the tab, large, over its content.
fn title(current: Signal<Tab>) -> View {
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .min_h(px(68.0))
        .pl(px(20.0))
        .pr_4()
        .pt_3()
        .pb_1()
        .child(
            text(move || current.get().title())
                .role(AccessibilityRole::Header)
                .number_of_lines(1)
                .flex_shrink(1.0)
                .text_size(px(34.0))
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_color(move || theme().foreground),
        )
}

/// The tabs, on a card that floats over the end of the page. The brand's
/// gradient is under the one that shows, and moves to the next.
fn bar(current: Signal<Tab>) -> impl IntoElement {
    view().px_4().pt(px(10.0)).pb_safe_area_plus(px(12.0)).child(fade()).child(
        tabs()
            .orientation(Axis::Horizontal)
            .accessibility_label(tr!("Các tab"))
            .indicator_style(|s| ui::wave(s.top(px(8.0)).bottom(px(8.0)).rounded(px(24.0))))
            .flex_row()
            .p_2()
            .rounded(px(32.0))
            .bg(move || theme().card)
            .shadow_lg()
            .children(Tab::ALL.map(|item| bar_tab(item, current))),
    )
}

/// Over the end of the list, so that no card is cut off in a line.
fn fade() -> View {
    view()
        .absolute()
        .left_0()
        .right_0()
        .top(px(-20.0))
        .h(px(20.0))
        .pointer_events(PointerEvents::None)
        .bg_linear_to_t()
        .gradient_from(move || theme().background)
        .gradient_to(move || theme().background.opacity(0.0))
}

/// Only the tab that shows has its name; the others say it to screen readers.
fn bar_tab(item: Tab, current: Signal<Tab>) -> impl IntoElement {
    let chosen = move || current.get() == item;
    let color = move || if chosen() { ui::on_wave() } else { theme().muted_foreground };
    let badge = computed(move || item.badge());
    // A longer number reaches further towards the name beside the icon.
    let room = move || match badge.with(|badge| badge.as_ref().map_or(0, String::len)) {
        1 if chosen() => px(2.0),
        2 if chosen() => px(9.0),
        3.. if chosen() => px(16.0),
        _ => px(0.0),
    };
    tab()
        .test_id(item.id())
        .selected(chosen)
        .accessibility_label(move || {
            Some(SharedString::from(match badge.get() {
                Some(count) => format!("{}, {count}", item.label()),
                None => item.label().to_owned(),
            }))
        })
        .on_press(move |_: &()| select(current, item))
        .h(px(48.0))
        .flex_1()
        .flex_grow(move || if chosen() { 2.2_f32 } else { 1.0 })
        .flex_row()
        .items_center()
        .justify_center()
        .gap_2()
        .child(
            view()
                .mr(room)
                .child(ui::changing_icon(
                    move || {
                        let (icon, filled) = item.icons();
                        if chosen() { filled } else { icon }
                    },
                    24.0,
                ).text_color(color))
                .child(when(
                    move || badge.with(Option::is_some),
                    move || {
                        view()
                            .absolute()
                            .left(px(13.0))
                            .top(px(-6.0))
                            .min_w(px(18.0))
                            .h(px(18.0))
                            .px_1()
                            .items_center()
                            .justify_center()
                            .rounded(px(9.0))
                            .bg(move || theme().destructive)
                            .child(
                                text(move || badge.get().unwrap_or_default())
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(move || theme().background),
                            )
                    },
                )),
        )
        .child(when(chosen, move || {
            text(item.label()).number_of_lines(1).text_sm().font_weight(FontWeight::BOLD).text_color(ui::on_wave)
        }))
}
