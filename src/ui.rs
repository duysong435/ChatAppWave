//! The app's look: every control the pages use. Colors are theme tokens.

use chrono::{DateTime, Local};
use nsh_base::{alert_dialog, button, input, nav_page, switch, theme};
use std::{f64::consts::TAU, sync::LazyLock};

use nsh_core::{
    StatusBarSetting,
    element::{ImageSrc, NavPage, Spring},
    prelude::*,
};

use crate::{
    call, icons,
    language,
    look::Look,
    nav, people,
    supabase::{
        ApiError,
        db::{Conversation, Profile},
        storage,
    },
};

/// The brand's gradient, under what is the user's own or the main thing to do.
/// Text on it is [`on_wave`].
pub(crate) fn wave<E: Styled>(element: E) -> E {
    element.bg_linear_to_br().gradient_from(wave_from).gradient_to(wave_to)
}

pub(crate) fn wave_from() -> AdaptiveColor {
    token("wave-from", theme().primary)
}

pub(crate) fn wave_to() -> AdaptiveColor {
    token("wave-to", theme().primary)
}

/// The color of what is written in a bubble: the user's own, or another.
pub(crate) fn ink(mine: Memo<bool>) -> impl Fn() -> AdaptiveColor + Copy + 'static {
    move || if mine.get() { on_wave() } else { theme().card_foreground }
}

pub(crate) fn on_wave() -> AdaptiveColor {
    token("wave-foreground", theme().primary_foreground)
}

/// One of the colors `theme.json` adds to the framework's.
fn token(name: &str, otherwise: AdaptiveColor) -> AdaptiveColor {
    theme().color(name).unwrap_or(otherwise)
}

/// Behind a conversation with something new in it.
pub(crate) fn unread() -> AdaptiveColor {
    token("unread", theme().accent)
}

/// A count that asks for no attention, and what is written on it.
pub(crate) fn quiet() -> (AdaptiveColor, AdaptiveColor) {
    (token("quiet", theme().muted), token("quiet-foreground", theme().muted_foreground))
}

/// The colors of a name, each for light and dark.
struct Tone {
    /// Behind the initial of a picture that is missing.
    face: (u32, u32),
    /// The initial, and the name itself.
    ink: (u32, u32),
}

pub(crate) const TONE_COUNT: usize = 7;

const TONES: [Tone; TONE_COUNT] = [
    Tone { face: (0x00ff_d9d1, 0x005c_2a23), ink: (0x007d_2219, 0x00ff_d0c7) },
    Tone { face: (0x00ff_dfbd, 0x0055_371a), ink: (0x006e_3a00, 0x00ff_d9b0) },
    Tone { face: (0x00e4_dbff, 0x003b_2f63), ink: (0x0047_2a96, 0x00dd_d1ff) },
    Tone { face: (0x00cd_eed3, 0x001f_4a2b), ink: (0x0017_5c2c, 0x00bd_eec7) },
    Tone { face: (0x00c2_ecee, 0x0012_484f), ink: (0x0000_535c, 0x00b0_ebef) },
    Tone { face: (0x00d3_e5ff, 0x001f_3f68), ink: (0x0017_4a8c, 0x00c9_dfff) },
    Tone { face: (0x00ff_d8e6, 0x005b_2a41), ink: (0x008a_1f4e, 0x00ff_cadd) },
];

fn pair((light, dark): (u32, u32)) -> AdaptiveColor {
    AdaptiveColor::new(rgb(light), rgb(dark))
}

/// The colors of a name: always the same ones.
fn tone(name: &str) -> &'static Tone {
    let sum = name.chars().fold(7_u32, |sum, c| sum.wrapping_mul(31).wrapping_add(u32::from(c)));
    &TONES[sum as usize % TONES.len()]
}

/// The color of a name in a conversation with several people.
pub(crate) fn name_color(name: &str) -> AdaptiveColor {
    pair(tone(name).ink)
}

/// The strong color of one of the tones, for what the user gives a color.
pub(crate) fn tone_ink(at: usize) -> AdaptiveColor {
    pair(TONES[at % TONE_COUNT].ink)
}

/// How what is pressed or chosen moves: quick, a little past its end.
pub(crate) fn springy() -> Spring {
    Spring { stiffness: 520.0, damping: 28.0, ..Spring::default() }
}

/// A page whose system header has the app's colors.
pub(crate) fn page() -> NavPage {
    // A call covers the pages with a dark screen, in the light theme too.
    let calling = computed(|| call::current().is_some());
    nav_page()
        .status_bar(move || {
            StatusBarSetting::from(if calling.get() { StatusBarStyle::Light } else { StatusBarStyle::Default })
        })
        .header_style_with(|s| {
            s.bg(theme().background).text_color(theme().foreground).tint_color(theme().primary)
        })
}

/// A page with a name, written in the app's font: Android's header has
/// its own.
pub(crate) fn titled_page(title: impl Into<SharedString>) -> NavPage {
    let title = title.into();
    page()
        .title(title.clone())
        .header_title(
            text(title.clone())
                .number_of_lines(1)
                .text_size(px(20.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().foreground),
        )
        .header(header(title, true))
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
        .bg(move || theme().muted)
        .border_1()
        .border_color(move || theme().muted)
        .focus(|s| s.border_color(move || theme().ring))
}

/// What holds a field and its buttons at the end of a page, in [`floating`].
pub(crate) fn bar() -> View {
    view()
        .flex_row()
        .items_end()
        .gap_1()
        .p(px(6.0))
        .rounded(px(30.0))
        .bg(move || theme().card)
        .shadow_md()
}

/// Keeps a [`bar`] off the edges, so that it floats over the page.
pub(crate) fn floating(bar: View) -> View {
    view()
        .px_3()
        .pt_2()
        .pb_safe_area_plus(px(10.0))
        // The keyboard covers the edge that has to stay free.
        .style_when(|| keyboard_height().0 > 0.0, |s| s.pb(px(10.0)))
        .child(bar)
}

/// The field of a [`bar`], which has no look of its own.
pub(crate) fn bar_field(placeholder: &'static str, value: Signal<String>) -> Input {
    field(placeholder, value)
        .multiline(true)
        .rounded(px(24.0))
        .bg(move || theme().card)
        .border_color(move || theme().card)
        .focus(|s| s.border_color(move || theme().card))
        .pl_2()
}

/// A field that searches as the user writes, with a way to empty it.
pub(crate) fn search_field(placeholder: &'static str, value: Signal<String>) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .h(px(52.0))
        .pl(px(18.0))
        .rounded(px(26.0))
        .bg(move || theme().card)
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
                    .accessibility_label(tr!("Xóa tìm kiếm"))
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
    look: Memo<Look>,
    enabled: impl Fn() -> bool + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    wave_button(icons::PAPER_PLANE_RIGHT_FILL, tr!("Gửi"), look, enabled, on_press)
}

/// As [`send_button`], with other ways to send for those who hold it.
pub(crate) fn send_or_hold(
    look: Memo<Look>,
    enabled: Memo<bool>,
    on_press: impl Fn() + 'static,
    on_hold: impl Fn() + 'static,
) -> impl IntoElement {
    // A button knows no long press.
    view()
        .role(AccessibilityRole::Button)
        .label(tr!("Gửi"))
        .bg_linear_to_br()
        .gradient_from(move || look.get().from())
        .gradient_to(move || look.get().to())
        .on_press(move || {
            if enabled.get_untracked() {
                on_press();
            }
        })
        .on_long_press(move || {
            if enabled.get_untracked() {
                haptic(Haptic::Impact(HapticImpact::Medium));
                on_hold();
            }
        })
        .flex_shrink_0()
        .w(px(56.0))
        .h(px(48.0))
        .rounded(px(24.0))
        .items_center()
        .justify_center()
        .transition_transform()
        .ease_spring(springy())
        .active(|s| s.scale(0.92))
        .style_when(move || !enabled.get(), |s| s.opacity(0.4))
        .child(icon(icons::PAPER_PLANE_RIGHT_FILL, 22.0).text_color(on_wave))
}

/// What to do next in a conversation, on its gradient.
pub(crate) fn wave_button(
    source: &'static str,
    label: &'static str,
    look: Memo<Look>,
    enabled: impl Fn() -> bool + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .bg_linear_to_br()
        .gradient_from(move || look.get().from())
        .gradient_to(move || look.get().to())
        .disabled(move || !enabled())
        .on_press(on_press)
        .accessibility_label(label)
        .flex_shrink_0()
        .w(px(56.0))
        .h(px(48.0))
        .rounded(px(24.0))
        .items_center()
        .justify_center()
        .transition_transform()
        .ease_spring(springy())
        .active(|s| s.scale(0.92))
        .disabled_style(|s| s.opacity(0.4))
        .child(icon(source, 22.0).text_color(on_wave))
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

/// The one action beside a tab's title, as an icon that `label` names.
pub(crate) fn title_button(
    source: &'static str,
    label: &'static str,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .on_press(on_press)
        .accessibility_label(label)
        .flex_shrink_0()
        .w(px(52.0))
        .h(px(48.0))
        .rounded(px(18.0))
        .items_center()
        .justify_center()
        .bg(move || theme().primary)
        .transition_transform()
        .ease_spring(springy())
        .active(|s| s.scale(0.92))
        .child(icon(source, 24.0).text_color(move || theme().primary_foreground))
}

/// An action in a header that stands out from [`icon_button`]s.
pub(crate) fn tonal_button(
    source: &'static str,
    label: &'static str,
    back: impl Fn() -> AdaptiveColor + 'static,
    ink: impl Fn() -> AdaptiveColor + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .on_press(on_press)
        .accessibility_label(label)
        .flex_shrink_0()
        .size(px(40.0))
        .rounded(px(15.0))
        .items_center()
        .justify_center()
        .bg(back)
        .transition_transform()
        .ease_spring(springy())
        .active(|s| s.scale(0.9))
        .child(icon(source, 22.0).text_color(ink))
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
        .min_h(px(50.0))
        .rounded(px(25.0))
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
        .justify_center()
        .px_5()
        .min_h(px(50.0))
        .rounded(px(25.0))
        .bg(move || theme().destructive.opacity(0.1))
        .active(|s| s.opacity(0.7))
        .disabled_style(|s| s.opacity(0.4))
        .child(
            text(label)
                .text_size(px(16.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().destructive),
        )
}

/// An action in a row, as a small filled button: the one to take, or another.
pub(crate) fn pill_button(
    label: &'static str,
    main: bool,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .on_press(on_press)
        .flex_shrink_0()
        .justify_center()
        .px(px(14.0))
        .min_h(px(36.0))
        .rounded(px(18.0))
        .bg(move || if main { theme().primary } else { theme().muted })
        .active(|s| s.opacity(0.6))
        .child(text(label).text_sm().font_weight(FontWeight::SEMIBOLD).text_color(move || {
            if main { theme().primary_foreground } else { theme().foreground }
        }))
}

/// An icon on a disc in the brand's light color, which `label` names.
pub(crate) fn round_button(
    source: &'static str,
    label: &'static str,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .on_press(on_press)
        .accessibility_label(label)
        .flex_shrink_0()
        .size(px(40.0))
        .rounded(px(20.0))
        .items_center()
        .justify_center()
        .bg(move || theme().accent)
        .active(|s| s.opacity(0.6))
        .child(icon(source, 21.0).text_color(move || theme().primary))
}

/// The background of an icon in a list of settings.
pub(crate) mod tile {
    pub(crate) const BLUE: u32 = 0x002f_80ed;
    pub(crate) const GREEN: u32 = 0x002b_a35b;
    pub(crate) const ORANGE: u32 = 0x00e0_7b25;
    pub(crate) const RED: u32 = 0x00d8_4a45;
    pub(crate) const TEAL: u32 = 0x0012_8f93;
    pub(crate) const VIOLET: u32 = 0x007c_57d8;
    pub(crate) const GRAY: u32 = 0x006b_7a83;
}

/// A setting: its icon on a colored tile, its name, and what is in it or how
/// it is set.
pub(crate) fn setting(
    source: &'static str,
    color: u32,
    title: &'static str,
    note: impl Fn() -> String + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .on_press(on_press)
        .accessibility_label(SharedString::from(title))
        .flex_row()
        .items_center()
        .gap(px(14.0))
        .px_4()
        .py(px(11.0))
        .active(|s| s.bg(move || theme().muted))
        .child(
            view()
                .size(px(36.0))
                .flex_shrink_0()
                .rounded(px(10.0))
                .items_center()
                .justify_center()
                .bg(rgb(color))
                .child(icon(source, 21.0).text_color(rgb(0x00ff_ffff))),
        )
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .child(text(title).text_size(px(16.0)).font_weight(FontWeight::MEDIUM).text_color(move || theme().card_foreground))
                .child(hint(note).number_of_lines(1)),
        )
        .child(icon(icons::CARET_RIGHT, 16.0).text_color(move || theme().muted_foreground))
}

/// Things that belong together, on a page with a [`grouped`] background.
pub(crate) fn card() -> View {
    view().rounded(px(24.0)).overflow_hidden().bg(move || theme().card)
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
    faced(name, picture, online, || false, || theme().card)
}

/// The other person of a conversation, or its group, on something `under`.
pub(crate) fn conversation_avatar(
    name: impl Fn() -> String + 'static,
    of: Memo<Option<Conversation>>,
    under: impl Fn() -> AdaptiveColor + 'static,
) -> impl IntoElement {
    let peer = computed(move || of.with(|of| of.as_ref().and_then(|of| of.peer_id.clone())));
    let online = computed(move || peer.with(|peer| peer.as_ref().is_some_and(|peer| people::is_online(peer))));
    let picture = computed(move || match peer.get() {
        Some(peer) => people::picture(&peer),
        None => of.with(|of| of.as_ref().and_then(|of| of.avatar_path.clone())),
    });
    let saved = computed(move || of.with(|of| of.as_ref().is_some_and(|of| of.is_saved)));
    let group = move || of.with(|of| of.as_ref().is_some_and(|of| of.is_group));
    faced(name, picture, online, group, under).child(when(saved, || {
        view()
            .absolute()
            .inset_0()
            .rounded(px(FACE * CORNER))
            .items_center()
            .justify_center()
            .bg_linear_to_br()
            .gradient_from(wave_from)
            .gradient_to(wave_to)
            .child(icon(icons::BOOKMARK_SIMPLE_FILL, 26.0).text_color(on_wave))
    }))
}

/// The size of a person or group in a list.
pub(crate) const FACE: f32 = 52.0;

fn faced(
    name: impl Fn() -> String + 'static,
    picture: Memo<Option<String>>,
    online: Memo<bool>,
    group: impl Fn() -> bool + 'static,
    under: impl Fn() -> AdaptiveColor + 'static,
) -> View {
    let under = computed(under);
    view().size(px(FACE)).flex_shrink_0().child(disc(name, picture, FACE, group)).child(when(online, move || {
        view()
            .absolute()
            .right(px(-2.0))
            .bottom(px(-2.0))
            .size(px(16.0))
            .rounded(px(8.0))
            .border_2()
            .border_color(move || under.get())
            .bg(rgb(0x0022_c55e))
            .label(tr!("Đang hoạt động"))
    }))
}

fn initial(name: &str) -> String {
    name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default()
}

/// Somebody's face beside what they wrote.
pub(crate) fn small_avatar(
    name: impl Fn() -> String + 'static,
    user: impl Fn() -> Option<String> + 'static,
    size: f32,
) -> impl IntoElement {
    disc(name, computed(move || user().and_then(|user| people::picture(&user))), size, || false)
}

/// How round a person's picture is, as a part of its size.
pub(crate) const CORNER: f32 = 0.36;

/// The outline of a group's picture: a flower of nine petals, as a clip path.
static PETALS: LazyLock<String> = LazyLock::new(|| {
    const POINTS: u32 = 90;
    let points = (0..POINTS).map(|at| {
        let turn = TAU * f64::from(at) / f64::from(POINTS);
        let reach = 46.0 + 4.0 * (9.0 * turn).cos();
        format!("{:.2}% {:.2}%", 50.0 + reach * turn.sin(), 50.0 - reach * turn.cos())
    });
    format!("polygon({})", points.collect::<Vec<_>>().join(", "))
});

/// The initial, which shows until the picture over it is there. A group's has a
/// shape of its own.
pub(crate) fn disc(
    name: impl Fn() -> String + 'static,
    picture: Memo<Option<String>>,
    size: f32,
    group: impl Fn() -> bool + 'static,
) -> impl IntoElement {
    let name = computed(name);
    view()
        .size(px(size))
        .overflow_hidden()
        .style_with(move |s| if group() { s.clip_path(PETALS.as_str()) } else { s.rounded(px(size * CORNER)) })
        .items_center()
        .justify_center()
        .bg(move || name.with(|name| pair(tone(name).face)))
        .child(
            text(move || name.with(|name| initial(name)))
                .text_size(px(size * 0.4))
                .font_weight(FontWeight::BOLD)
                .text_color(move || name.with(|name| name_color(name))),
        )
        .child(when(
            move || picture.with(Option::is_some),
            move || {
                image(move || storage::picture_url(&picture.get().unwrap_or_default()))
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .size(px(size))
            },
        ))
}

/// One of several ways to see a list, chosen or not.
pub(crate) fn chip(
    label: impl Into<SharedString>,
    chosen: impl Fn() -> bool + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let (chosen, label) = (computed(chosen), label.into());
    let shown = label.clone();
    button()
        .on_press(on_press)
        .accessibility_label(move || {
            Some(if chosen.get() { tr!("{label}, đang chọn", label).into() } else { label.clone() })
        })
        .h(px(40.0))
        .justify_center()
        .px(px(18.0))
        .rounded(move || if chosen.get() { px(14.0) } else { px(20.0) })
        .bg(move || if chosen.get() { theme().primary } else { theme().accent })
        .transition_all()
        .ease_spring(springy())
        .active(|s| s.scale(0.95))
        .child(
            text(shown)
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || if chosen.get() { theme().primary_foreground } else { theme().foreground }),
        )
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
        // The name first, the switch at the end of the line.
        .flex_row_reverse()
        .justify_between()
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
    let nickname = people::nickname(&person.id);
    let handle = match &nickname {
        Some(_) => format!("@{} · {}", person.username, person.display_name),
        None => format!("@{}", person.username),
    };
    let name = nickname.unwrap_or_else(|| person.display_name.clone());
    let shown = name.clone();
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
                    text(shown)
                        .number_of_lines(1)
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                )
                .child(
                    // A long username must not push the note off the row.
                    hint(match note {
                        Some(note) => format!("{note} · {handle}"),
                        None => handle,
                    })
                    .number_of_lines(1),
                ),
        )
}

/// The title over a part of a page.
pub(crate) fn section(label: impl IntoReactive<SharedString>) -> impl IntoElement {
    text(label)
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .pt_3()
        .text_color(move || theme().primary)
}

/// A page's content that scrolls.
pub(crate) fn scroll_body(content: View) -> impl IntoElement {
    scrolling(content.pb_safe_area_plus(px(16.0)))
}

/// A tab's content that scrolls: the bar under it covers the safe area.
pub(crate) fn tab_body(content: View) -> impl IntoElement {
    scrolling(content.pb_4())
}

/// A tab of [`card`]s, on a background they stand out from.
pub(crate) fn grouped_tab(content: View) -> Scroll {
    scrolling(content.pb_4()).bg(move || theme().secondary)
}

/// A page of [`card`]s, on a background they stand out from.
pub(crate) fn grouped_body(content: View) -> Scroll {
    scrolling(content.pb_safe_area_plus(px(16.0))).bg(move || theme().secondary)
}

/// As [`grouped_body`], for content that reaches the edges.
pub(crate) fn wide_body(content: View) -> Scroll {
    bare(content.pb_safe_area_plus(px(16.0))).bg(move || theme().secondary)
}

fn scrolling(content: View) -> Scroll {
    bare(content.px_4().pt_4().gap_3()).bg(move || theme().background)
}

fn bare(content: View) -> Scroll {
    scroll()
        .flex_1()
        .keyboard_taps(KeyboardTaps::Handled)
        .keyboard_dismiss_mode(KeyboardDismissMode::OnDrag)
        .child(content)
}

/// Loads again when pulled down. The spinner stays until the page is no longer
/// `busy`: Android's own starts with the pull, and ends only when told to.
pub(crate) fn pulled(page: Scroll, busy: Signal<bool>, load: impl Fn() + 'static) -> Scroll {
    let spins = signal(false);
    effect(move || {
        if !busy.get() {
            spins.set(false);
        }
    });
    page.refreshing(move || spins.get()).on_refresh(move |_: &()| {
        spins.set(true);
        load();
    })
}

/// Asks before something that others notice or that cannot be undone. Android cuts
/// a title after two lines, so what follows the question goes under it.
pub(crate) async fn confirm(question: &str, action: &str) -> bool {
    let (title, rest) = match question.split_once("? ") {
        Some((title, rest)) => (format!("{title}?"), Some(rest.to_owned())),
        None => (question.to_owned(), None),
    };
    let mut dialog = alert_dialog().title(title);
    if let Some(rest) = rest {
        dialog = dialog.description(rest);
    }
    dialog
        .cancel("cancel", tr!("Hủy"))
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
    /// The work ends early when the view that began it goes, as a button that is
    /// there only while there is something to save: others can still be pressed.
    struct Busy(Signal<bool>);
    impl Drop for Busy {
        fn drop(&mut self) {
            let _ = self.0.try_set(false);
        }
    }
    busy.set(true);
    error.set(None);
    let working = Busy(busy);
    spawn(async move {
        let result = work.await;
        drop(working);
        if let Err(problem) = result {
            let _ = error.try_set(Some(problem.message()));
        }
    });
}

/// The header of the desktops; iOS and Android draw the system's.
pub(crate) fn header(title: impl IntoReactive<SharedString>, back: bool) -> View {
    header_of(
        text(title)
            .flex_1()
            .number_of_lines(1)
            .text_size(px(18.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(move || theme().foreground),
        back,
    )
}

/// As [`header`], with more than words for a title.
pub(crate) fn header_of(title: impl IntoElement, back: bool) -> View {
    view()
        .h(px(56.0))
        .flex_row()
        .items_center()
        .gap_2()
        .px_3()
        .bg(move || theme().background)
        .child(back.then(|| text_button(tr!("Quay lại"), nav::pop)))
        .child(title)
}

/// A server time as this device's: the hour today, the date before.
pub(crate) fn short_time(timestamp: &str) -> String {
    let Ok(at) = DateTime::parse_from_rfc3339(timestamp) else {
        return String::new();
    };
    let at = at.with_timezone(&Local);
    let format = if at.date_naive() == Local::now().date_naive() { "%H:%M" } else { language::either("%d/%m", "%-d %b") };
    at.format(format).to_string()
}

/// The day of a server time, as the line between two days says it.
pub(crate) fn day(timestamp: &str) -> Option<String> {
    let day = DateTime::parse_from_rfc3339(timestamp).ok()?.with_timezone(&Local).date_naive();
    Some(match (Local::now().date_naive() - day).num_days() {
        0 => tr!("Hôm nay").to_owned(),
        1 => tr!("Hôm qua").to_owned(),
        _ => day.format(language::either("%d/%m/%Y", "%-d %b %Y")).to_string(),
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

/// How long ago a server time was, on its day; the time itself later on.
pub(crate) fn ago(timestamp: &str) -> String {
    let Ok(at) = DateTime::parse_from_rfc3339(timestamp) else {
        return String::new();
    };
    match (chrono::Utc::now() - at.to_utc()).num_minutes() {
        ..1 => tr!("Vừa xong").to_owned(),
        minutes @ 1..60 => tr!("{minutes} phút trước", minutes),
        minutes @ 60..1440 => tr!("{0} giờ trước", minutes / 60),
        _ => moment(timestamp),
    }
}

pub(crate) fn hour(timestamp: &str) -> String {
    DateTime::parse_from_rfc3339(timestamp)
        .map(|at| at.with_timezone(&Local).format("%H:%M").to_string())
        .unwrap_or_default()
}
