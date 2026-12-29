//! The app's look: every control the pages use. Colors are theme tokens.

use chrono::{DateTime, Local};
use nsh_base::{alert_dialog, button, input, nav_page, switch, theme};
use nsh_core::{
    element::{ImageSrc, NavPage},
    prelude::*,
};

use crate::{
    icons, nav, people,
    supabase::{
        ApiError,
        db::{Conversation, Profile},
        storage,
    },
};

/// A page whose system header has the app's colors.
pub(crate) fn page() -> NavPage {
    nav_page().header_style_with(|s| {
        s.bg(theme().background).text_color(theme().foreground).tint_color(theme().primary)
    })
}

/// A text field.
pub(crate) fn field(placeholder: &'static str, value: Signal<String>) -> Input {
    input()
        .value(move || value.get())
        .on_change(move |text: &str| value.set(text.to_owned()))
        .placeholder(placeholder)
        .placeholder_color(|| color(theme().muted_foreground))
        .caret_color(|| color(theme().primary))
        .text_color(move || theme().foreground)
        .text_size(px(16.0))
        .px_4()
        .py_3()
        .rounded(move || theme().radius)
        .border_1()
        .border_color(move || theme().input)
        .focus(|s| s.border_color(move || theme().ring))
}

/// A field that searches as the user writes, with a way to empty it.
pub(crate) fn search_field(placeholder: &'static str, value: Signal<String>) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .h(px(44.0))
        .pl_3()
        .rounded(px(22.0))
        .bg(move || theme().muted)
        .child(icon(icons::MAGNIFYING_GLASS, 20.0).text_color(move || theme().muted_foreground))
        .child(
            input()
                .value(move || value.get())
                .on_change(move |text: &str| value.set(text.to_owned()))
                .placeholder(placeholder)
                .placeholder_color(|| color(theme().muted_foreground))
                .caret_color(|| color(theme().primary))
                .text_color(move || theme().foreground)
                .text_size(px(16.0))
                .max_length(100_u32)
                .auto_correct(false)
                .flex_1()
                .px_3()
                .py_2(),
        )
        .child(when(
            move || value.with(|value| !value.is_empty()),
            move || {
                button()
                    .on_press(move || value.set(String::new()))
                    .accessibility_label("Xóa tìm kiếm")
                    .p_3()
                    .active(|s| s.opacity(0.6))
                    .child(icon(icons::X, 18.0).text_color(move || theme().muted_foreground))
            },
        ))
}

/// One of [`icons`], in the color of its text.
pub(crate) fn icon(source: &'static str, size: f32) -> Svg {
    changing_icon(move || source, size)
}

pub(crate) fn changing_icon(source: impl Fn() -> &'static str + 'static, size: f32) -> Svg {
    svg(move || ImageSrc::svg_markup(source())).size(px(size)).flex_shrink_0()
}

/// A line of small text after its icon.
pub(crate) fn icon_hint(
    source: impl Fn() -> &'static str + 'static,
    label: impl IntoReactive<SharedString>,
) -> View {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .child(changing_icon(source, 16.0).text_color(move || theme().muted_foreground))
        .child(hint(label).number_of_lines(1).flex_shrink(1.0))
}

/// Sends what was written or recorded.
pub(crate) fn send_button(
    enabled: impl Fn() -> bool + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .disabled(move || !enabled())
        .on_press(on_press)
        .accessibility_label("Gửi")
        .size(px(46.0))
        .rounded(px(23.0))
        .items_center()
        .justify_center()
        .bg(move || theme().primary)
        .active(|s| s.opacity(0.7))
        .disabled_style(|s| s.opacity(0.4))
        .child(icon(icons::PAPER_PLANE_RIGHT_FILL, 22.0).text_color(move || theme().primary_foreground))
}

/// An action in a header, as an icon that `label` names.
pub(crate) fn icon_button(
    source: &'static str,
    label: &'static str,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .on_press(on_press)
        .accessibility_label(label)
        .p_2()
        .active(|s| s.opacity(0.6))
        .child(icon(source, 24.0).text_color(move || theme().foreground))
}

/// The main action of a page.
pub(crate) fn primary_button(
    label: impl IntoReactive<SharedString>,
    enabled: impl Fn() -> bool + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .disabled(move || !enabled())
        .on_press(on_press)
        .items_center()
        .justify_center()
        .px_5()
        .py_3()
        .rounded(move || theme().radius)
        .bg(move || theme().primary)
        .active(|s| s.opacity(0.7))
        .disabled_style(|s| s.opacity(0.4))
        .child(
            text(label)
                .text_size(px(16.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().primary_foreground),
        )
}

/// An action that destroys something.
pub(crate) fn danger_button(
    label: &'static str,
    enabled: impl Fn() -> bool + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .disabled(move || !enabled())
        .on_press(on_press)
        .items_center()
        .px_5()
        .py_3()
        .rounded(move || theme().radius)
        .border_1()
        .border_color(move || theme().destructive)
        .active(|s| s.opacity(0.7))
        .disabled_style(|s| s.opacity(0.4))
        .child(
            text(label)
                .text_size(px(16.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().destructive),
        )
}

/// A quiet action: a word in the brand's color.
pub(crate) fn text_button(
    label: impl IntoReactive<SharedString>,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .on_press(on_press)
        .px_2()
        .py_2()
        .active(|s| s.opacity(0.6))
        .child(
            text(label)
                .text_size(px(16.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || theme().primary),
        )
}

/// A person's picture, or initial, on a disc, with a dot while they are online.
pub(crate) fn avatar(
    name: impl Fn() -> String + 'static,
    user: impl Fn() -> Option<String> + 'static,
) -> impl IntoElement {
    let user = computed(user);
    let online = computed(move || user.with(|user| user.as_ref().is_some_and(|user| people::is_online(user))));
    let picture = computed(move || user.with(|user| user.as_ref().and_then(|user| people::picture(user))));
    faced(name, picture, online)
}

/// The other person of a conversation, or its group.
pub(crate) fn conversation_avatar(
    name: impl Fn() -> String + 'static,
    of: Memo<Option<Conversation>>,
) -> impl IntoElement {
    let peer = computed(move || of.with(|of| of.as_ref().and_then(|of| of.peer_id.clone())));
    let online = computed(move || peer.with(|peer| peer.as_ref().is_some_and(|peer| people::is_online(peer))));
    let picture = computed(move || match peer.get() {
        Some(peer) => people::picture(&peer),
        None => of.with(|of| of.as_ref().and_then(|of| of.avatar_path.clone())),
    });
    faced(name, picture, online)
}

fn faced(
    name: impl Fn() -> String + 'static,
    picture: Memo<Option<String>>,
    online: Memo<bool>,
) -> impl IntoElement {
    view().size(px(46.0)).flex_shrink_0().child(disc(name, picture, 46.0)).child(when(online, || {
        view()
            .absolute()
            .right(px(0.0))
            .bottom(px(0.0))
            .size(px(14.0))
            .rounded(px(7.0))
            .border_2()
            .border_color(move || theme().background)
            .bg(rgb(0x0022_c55e))
            .label("Đang hoạt động")
    }))
}

/// The initial, which shows until the picture over it is there.
pub(crate) fn disc(
    name: impl Fn() -> String + 'static,
    picture: Memo<Option<String>>,
    size: f32,
) -> impl IntoElement {
    view()
        .size(px(size))
        .rounded(px(size / 2.0))
        .items_center()
        .justify_center()
        .bg(move || theme().accent)
        .child(
            text(move || name().chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default())
                .text_size(px(size * 0.4))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().primary),
        )
        .child(when(
            move || picture.with(Option::is_some),
            move || {
                image(move || storage::picture_url(&picture.get().unwrap_or_default()))
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .size(px(size))
                    .rounded(px(size / 2.0))
            },
        ))
}

/// Something that is on or off.
pub(crate) fn switch_row(
    label: &'static str,
    on: impl Fn() -> bool + 'static,
    change: impl Fn(bool) + 'static,
) -> impl IntoElement {
    switch()
        .checked(on)
        .on_change(move |&on: &bool| change(on))
        .flex_row()
        .items_center()
        .gap_3()
        .py_2()
        .track_class("w-11 rounded-full bg-input p-0.5 transition-colors checked:bg-primary")
        .thumb_class("size-5 rounded-full bg-background transition-transform checked:translate-x-5")
        .child(text(label).text_size(px(16.0)).text_color(move || theme().foreground))
}

/// Secondary text.
pub(crate) fn hint(label: impl IntoReactive<SharedString>) -> Text {
    text(label).text_sm().text_color(move || theme().muted_foreground)
}

/// An error under what caused it; nothing while there is none.
pub(crate) fn error_line(error: Signal<Option<&'static str>>) -> impl IntoElement {
    when(
        move || error.get().is_some(),
        move || {
            text(move || error.get().unwrap_or_default())
                .text_sm()
                .text_color(move || theme().destructive)
        },
    )
}

/// A person: who they are, and what can be done about them.
pub(crate) fn person_row(person: &Profile, note: Option<&str>) -> View {
    let name = person.display_name.clone();
    let handle = format!("@{}", person.username);
    let id = person.id.clone();
    view()
        .flex_row()
        .items_center()
        .gap_3()
        .py_2()
        .child(avatar(move || name.clone(), move || Some(id.clone())))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    text(person.display_name.clone())
                        .number_of_lines(1)
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                )
                .child(
                    hint(match note {
                        Some(note) => format!("{handle} · {note}"),
                        None => handle,
                    })
                    .number_of_lines(1),
                ),
        )
}

/// The title over a part of a page.
pub(crate) fn section(label: impl IntoReactive<SharedString>) -> impl IntoElement {
    hint(label).font_weight(FontWeight::SEMIBOLD).pt_3()
}

/// A page's content that scrolls.
pub(crate) fn scroll_body(content: View) -> impl IntoElement {
    scrolling(content.pb_safe_area_plus(px(16.0)))
}

/// A tab's content that scrolls: the bar under it covers the safe area.
pub(crate) fn tab_body(content: View) -> impl IntoElement {
    scrolling(content.pb_4())
}

fn scrolling(content: View) -> impl IntoElement {
    scroll()
        .flex_1()
        .bg(move || theme().background)
        .keyboard_taps(KeyboardTaps::Handled)
        .keyboard_dismiss_mode(KeyboardDismissMode::OnDrag)
        .child(content.px_4().pt_4().gap_3())
}

/// Asks before something that others notice or that cannot be undone.
pub(crate) async fn confirm(title: &str, action: &str) -> bool {
    alert_dialog()
        .title(title.to_owned())
        .cancel("cancel", "Hủy")
        .destructive("go", action.to_owned())
        .show()
        .await
        .is_ok_and(|answer| answer.action.as_deref() == Some("go"))
}

/// Runs one request at a time for a page, and shows its error there. The page
/// may be gone when it ends (a group left), hence `try_set`.
pub(crate) fn attempt(
    busy: Signal<bool>,
    error: Signal<Option<&'static str>>,
    work: impl Future<Output = Result<(), ApiError>> + 'static,
) {
    if busy.get_untracked() {
        return;
    }
    busy.set(true);
    error.set(None);
    spawn(async move {
        let result = work.await;
        let _ = busy.try_set(false);
        if let Err(problem) = result {
            let _ = error.try_set(Some(problem.message()));
        }
    });
}

/// The header of the desktops; iOS and Android draw the system's.
pub(crate) fn header(title: impl IntoReactive<SharedString>, back: bool) -> View {
    view()
        .h(px(56.0))
        .flex_row()
        .items_center()
        .gap_2()
        .px_3()
        .border_b_1()
        .border_color(move || theme().border)
        .child(back.then(|| text_button("Quay lại", nav::pop)))
        .child(
            text(title)
                .flex_1()
                .number_of_lines(1)
                .text_size(px(18.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().foreground),
        )
}

/// A server time as this device's: the hour today, the date before.
pub(crate) fn short_time(timestamp: &str) -> String {
    let Ok(at) = DateTime::parse_from_rfc3339(timestamp) else {
        return String::new();
    };
    let at = at.with_timezone(&Local);
    let format = if at.date_naive() == Local::now().date_naive() { "%H:%M" } else { "%d/%m" };
    at.format(format).to_string()
}

/// The day of a server time, as the line between two days says it.
pub(crate) fn day(timestamp: &str) -> Option<String> {
    let day = DateTime::parse_from_rfc3339(timestamp).ok()?.with_timezone(&Local).date_naive();
    Some(match (Local::now().date_naive() - day).num_days() {
        0 => "Hôm nay".to_owned(),
        1 => "Hôm qua".to_owned(),
        _ => day.format("%d/%m/%Y").to_string(),
    })
}

/// "1:05".
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub(crate) fn clock(seconds: f64) -> String {
    let seconds = seconds.clamp(0.0, 359_999.0) as u32;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// A server time in full, by this device's clock.
pub(crate) fn moment(timestamp: &str) -> String {
    day(timestamp).map(|day| format!("{day}, {}", hour(timestamp))).unwrap_or_default()
}

pub(crate) fn hour(timestamp: &str) -> String {
    DateTime::parse_from_rfc3339(timestamp)
        .map(|at| at.with_timezone(&Local).format("%H:%M").to_string())
        .unwrap_or_default()
}
