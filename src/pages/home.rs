//! The tabs under every other page: conversations, posts, friends,
//! the account.

use nsh_base::{tab, tabs, theme};
use nsh_core::{
    element::NavPage,
    geometry::Axis,
    mobile::{TabBarItem, TabIcon, tab_bar},
    platform::Os,
    prelude::*,
};

use super::{account, chats, edit_button, feed, friends};
use crate::{
    chat, icons,
    nav::{self, Route},
    people, ui,
};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Tab {
    Chats,
    Feed,
    Friends,
    Account,
}

impl Tab {
    const ALL: [Self; 4] = [Self::Chats, Self::Feed, Self::Friends, Self::Account];

    fn label(self) -> &'static str {
        match self {
            Self::Chats => "Trò chuyện",
            Self::Feed => "Bảng tin",
            Self::Friends => "Bạn bè",
            Self::Account => "Tài khoản",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Chats => "Wave",
            _ => self.label(),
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
            Self::Feed | Self::Account => 0,
        };
        match count {
            ..=0 => None,
            1..100 => Some(count.to_string()),
            _ => Some("99+".to_owned()),
        }
    }
}

/// The unread messages of the conversations neither muted nor put away.
fn unread() -> i64 {
    (0..chat::conversation_count())
        .filter_map(chat::conversation_at)
        .filter(|conversation| !conversation.muted && !conversation.archived)
        .map(|conversation| conversation.unread)
        .sum()
}

pub(crate) fn home() -> NavPage {
    let current = signal(Tab::Chats);
    let is = move |tab: Tab| move || current.get() == tab;
    let actions = move || view()
            .child(when(is(Tab::Chats), chat_actions))
            .child(when(is(Tab::Account), edit_button));

    ui::page()
        .title(move || current.get().title())
        .header_right(actions())
        .header(ui::header(move || current.get().title(), false).child(actions()))
        .child(
            view()
                .flex_1()
                .bg(move || theme().background)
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
    ui::icon_button(icons::USERS_THREE_FILL, "Tạo nhóm", || nav::push(Route::PickFriends(None)))
}

fn select(current: Signal<Tab>, tab: Tab) {
    if current.get_untracked() != tab {
        dismiss_keyboard();
        current.set(tab);
    }
}

/// The system's bar on iOS and Android; the desktops have none.
fn bar(current: Signal<Tab>) -> AnyElement {
    if !matches!(os(), Os::Ios | Os::Android) {
        return desktop_bar(current).into_element();
    }
    let items = || {
        Tab::ALL
            .map(|tab| {
                let (icon, chosen) = tab.icons();
                let item = TabBarItem::new(tab.label())
                    .icon(TabIcon::svg(icon))
                    .selected_icon(TabIcon::svg(chosen));
                match tab.badge() {
                    Some(count) => item.badge(count),
                    None => item,
                }
            })
            .to_vec()
    };
    tab_bar()
        .test_id("tabs")
        // At least iOS's height, before the system reports the bar's own.
        .min_h(px(49.0))
        .items(items)
        .selected_index(move || current.get() as u32)
        .on_change(move |index: &u32| {
            if let Some(tab) = Tab::ALL.get(*index as usize) {
                select(current, *tab);
            }
        })
        .into_element()
}

fn desktop_bar(current: Signal<Tab>) -> impl IntoElement {
    tabs()
        .orientation(Axis::Horizontal)
        .flex_row()
        .border_t_1()
        .border_color(move || theme().border)
        .children(Tab::ALL.map(|item| desktop_tab(item, current)))
}

fn desktop_tab(item: Tab, current: Signal<Tab>) -> impl IntoElement {
    let color = move || {
        if current.get() == item { theme().primary } else { theme().muted_foreground }
    };
    let badge = computed(move || item.badge());
    tab()
        .selected(move || current.get() == item)
        .accessibility_label(move || {
            Some(SharedString::from(match badge.get() {
                Some(count) => format!("{}, {count}", item.label()),
                None => item.label().to_owned(),
            }))
        })
        .on_press(move |_: &()| select(current, item))
        .flex_1()
        .items_center()
        .gap_1()
        .py_2()
        .child(
            view()
                .child(ui::changing_icon(
                    move || {
                        let (icon, chosen) = item.icons();
                        if current.get() == item { chosen } else { icon }
                    },
                    24.0,
                ).text_color(color))
                .child(when(
                    move || badge.with(Option::is_some),
                    move || {
                        view()
                            .absolute()
                            .left(px(14.0))
                            .top(px(-4.0))
                            .px_1()
                            .rounded(px(8.0))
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
        .child(text(item.label()).text_xs().font_weight(FontWeight::MEDIUM).text_color(color))
}
