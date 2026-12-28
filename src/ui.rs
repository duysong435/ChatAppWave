//! The app's look: every control the pages use. Colors are theme tokens.

use chrono::{DateTime, Local};
use nsh_base::{alert_dialog, button, input, nav_page, theme};
use nsh_core::{element::NavPage, prelude::*};

use crate::{
    nav,
    supabase::{ApiError, db::Profile},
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

/// A person's initial on a disc.
pub(crate) fn avatar(name: impl Fn() -> String + 'static) -> impl IntoElement {
    view()
        .size(px(46.0))
        .rounded(px(23.0))
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .bg(move || theme().accent)
        .child(
            text(move || name().chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default())
                .text_size(px(18.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().primary),
        )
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
pub(crate) fn person_row(person: &Profile, note: Option<&'static str>) -> View {
    let name = person.display_name.clone();
    let handle = format!("@{}", person.username);
    view()
        .flex_row()
        .items_center()
        .gap_3()
        .py_2()
        .child(avatar(move || name.clone()))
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
    scroll()
        .flex_1()
        .bg(move || theme().background)
        .keyboard_taps(KeyboardTaps::Handled)
        .keyboard_dismiss_mode(KeyboardDismissMode::OnDrag)
        .child(content.p_4().gap_3().pb_safe_area_plus(px(16.0)))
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

pub(crate) fn hour(timestamp: &str) -> String {
    DateTime::parse_from_rfc3339(timestamp)
        .map(|at| at.with_timezone(&Local).format("%H:%M").to_string())
        .unwrap_or_default()
}
