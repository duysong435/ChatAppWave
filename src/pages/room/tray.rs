//! The pictures and videos on the device, where the stickers are too: under the
//! message field, and drawn up over the messages to see more of them. Over them is
//! what else can be sent.

use nsh_base::{button, theme};
use nsh_core::{element::AnimatedNode, image::ImageData, picker::PickedFile, prelude::*};

use super::{
    compose::{Composer, What, attach},
    round,
};
use crate::{
    chat,
    gallery::{self, Access, Item},
    icons,
    look::Look,
    media::{self, edit},
    nav::{self, Goes, Route},
    nearby,
    pages::friends::settings_button,
    supabase::db::Kind,
    ui,
};

/// How much of it shows before it is drawn up, without the edge of the screen.
const RESTING: f32 = 320.0;
const COLUMNS: usize = 3;
const GAP: f32 = 2.0;
/// What a message can be sent with.
const MAX: usize = 10;
/// A flick this fast, in points a second, goes on by itself.
const FLICK: f32 = 500.0;

/// The tray of a conversation, and what is chosen in it.
#[derive(Clone, Copy)]
pub(super) struct Tray {
    pub(super) open: Signal<bool>,
    /// In the order they were chosen.
    pub(super) chosen: Signal<Vec<Item>>,
    pub(super) once: Signal<bool>,
    /// The copy of a picture that is being changed, by its id.
    changing: Signal<Option<String>>,
    /// That copy is being made.
    copying: Signal<bool>,
}

impl Tray {
    pub(super) fn new() -> Self {
        Self { open: signal(false), chosen: signal(Vec::new()), once: signal(false), changing: signal(None), copying: signal(false) }
    }

    /// Whether anything is chosen (tracked).
    pub(super) fn any(self) -> bool {
        self.chosen.with(|chosen| !chosen.is_empty())
    }

    /// Opens or closes it; what is chosen stays.
    pub(super) fn toggle(self) {
        let open = !self.open.get_untracked();
        self.open.set(open);
        if open {
            dismiss_keyboard();
        }
    }

    pub(super) fn clear(self) {
        batch(|| {
            self.chosen.set(Vec::new());
            self.once.set(false);
        });
    }

    /// Sends what is chosen and then `words`, and says so if something could not be.
    pub(super) fn send(self, conversation: &str, words: String, silent: bool, Composer { reply, error, .. }: Composer) {
        let chosen = self.chosen.get_untracked();
        if chosen.is_empty() {
            return;
        }
        let once = self.once.get_untracked() && can_be_once(&chosen);
        let all = chat::send_chosen(conversation, chosen, reply.get_untracked(), once, words, silent);
        batch(|| {
            self.clear();
            self.open.set(false);
            reply.set(None);
        });
        spawn(async move {
            if all.recv().await == Ok(false) {
                let _ = error.try_set(Some(tr!("Có ảnh hoặc video không gửi được: không đọc được, hoặc quá lớn (video đến 100 MB, ảnh GIF đến 25 MB).")));
            }
        });
    }
}

/// Has the picture that is chosen changed before it is sent.
fn change(conversation: SharedString, Composer { tray, error, .. }: Composer) {
    let room = Route::Room(conversation.to_string());
    // A second press would open it again, maybe after the user is done.
    let first = !tray.copying.get_untracked() && nav::is_on_top(&room);
    let Some(item) = tray.chosen.with_untracked(|chosen| chosen.first().cloned()).filter(|_| first) else {
        return;
    };
    tray.copying.set(true);
    spawn(async move {
        let id = uuid::Uuid::new_v4().to_string();
        let copied = match media::place(&id) {
            Some(to) => gallery::copy(item.clone(), to).await,
            None => None,
        };
        let _ = tray.copying.try_set(false);
        let Some(copied) = copied else {
            media::discard(&id);
            let _ = error.try_set(Some(tr!("Không đọc được ảnh này.")));
            return;
        };
        let picture = media::describe(&conversation, &id, Kind::Image, &item.name, &copied.mime, media::size(&id));
        media::want(&picture);
        // Not over what the user went on to meanwhile.
        if nav::is_on_top(&room) && tray.changing.try_set(Some(id.clone())) {
            nav::push(Route::EditPicture(picture, Goes::Tray(conversation.to_string())));
        } else {
            media::forget(&id);
        }
    });
}

/// Sends the picture once it comes back changed.
fn send_changed(conversation: SharedString, Composer { reply, error, tray, .. }: Composer) {
    effect(move || {
        let Some(changed) = tray.changing.get().and_then(|id| edit::take_back(&id)) else {
            return;
        };
        let file = PickedFile::new("anh", changed.mime, ImageData::new(changed.bytes));
        let (answered, once) = (reply.get_untracked(), tray.once.get_untracked());
        let sent = chat::send_files(&conversation, vec![file], Kind::Image, answered, once);
        batch(|| {
            tray.changing.set(None);
            tray.clear();
            tray.open.set(false);
            reply.set(None);
            if !sent {
                error.set(Some(tr!("Không gửi được ảnh. Có thể máy hết chỗ trống.")));
            }
        });
    });
}

fn can_be_once(chosen: &[Item]) -> bool {
    matches!(chosen, [only] if !only.is_video())
}

/// The room the tray takes under the message field.
pub(super) fn resting() -> f32 {
    RESTING + safe_area().bottom.0
}

/// Where a tray goes that is let go `at` points under its top, moving at `speed`
/// points a second; `None`: it closes. It is `full` points high, and `rest` points
/// under its top while it is not drawn up.
fn settle(at: f32, speed: f32, from: f32, rest: f32, full: f32) -> Option<f32> {
    if speed <= -FLICK {
        return Some(0.0);
    }
    if speed >= FLICK {
        // From the top it stops halfway first.
        return if from < rest && at < rest { Some(rest) } else { None };
    }
    if at > rest + (full - rest) * 0.35 {
        return None;
    }
    Some(if at < rest / 2.0 { 0.0 } else { rest })
}

/// `value`, kept between 0 and `most`.
fn held(value: &AnimatedValue, most: &AnimatedValue) -> AnimatedNode {
    value.div(most).interpolate(&[0.0, 1.0], &[0.0, 1.0]).mul(most)
}

/// Over the messages, as the last child of what is under the page's header.
pub(super) fn tray(conversation: SharedString, state: Composer) -> impl IntoElement {
    let Composer { look, tray, .. } = state;
    if gallery::AVAILABLE {
        spawn(gallery::open());
    }
    send_changed(conversation.clone(), state);
    // How high it is, and how far under its top it rests.
    let size = signal(None::<(f32, f32)>);
    let up = signal(false);
    let screen = untracked(window).height.0;
    let (drag, full, rest) = (animated_value(screen), animated_value(screen), animated_value(screen));
    let go = move |to: f32, speed: f32| {
        let mut spring = Spring::new(300.0).damping_ratio(1.0);
        spring.velocity = Some(speed);
        up.set(to == 0.0);
        if reduce_motion() {
            drag.set(to);
        } else {
            drop(drag.spring(to, spring));
        }
    };
    let laid_out = move |frame: &Bounds<Points>| {
        let height = frame.size.height.0.max(1.0);
        let now = (height, (height - untracked(resting)).max(1.0));
        let before = size.get_untracked();
        if before == Some(now) {
            return;
        }
        size.set(Some(now));
        full.set(now.0);
        rest.set(now.1);
        if before.is_none() {
            // It comes in from under the edge of the screen.
            drag.set(now.0);
            go(now.1, 0.0);
        } else if !up.get_untracked() {
            drag.set(now.1);
        }
    };
    let released = move |pan: &PanEvent| {
        let Some((full, rest)) = size.get_untracked() else {
            return;
        };
        let from = if up.get_untracked() { 0.0 } else { rest };
        let at = pan.value_y.unwrap_or(from);
        // A drag that the list kept moved nothing.
        let speed = if pan.cancelled || (at - from).abs() < 0.5 { 0.0 } else { pan.velocity_y };
        match settle(at, speed, from, rest, full) {
            Some(to) => go(to, speed),
            None => tray.open.set(false),
        }
    };
    let change = move || {
        if let Some((_, rest)) = size.get_untracked() {
            go(if up.get_untracked() { rest } else { 0.0 }, 0.0);
        }
    };
    // Android's back button, but not from under another page.
    let room = Route::Room(conversation.to_string());
    on_back_press(move || {
        let here = nav::is_on_top(&room);
        if here {
            if up.get_untracked() { change() } else { tray.open.set(false) }
        }
        here
    });

    let handle = button()
        .on_press(change)
        .accessibility_label(move || Some(if up.get() { tr!("Thu nhỏ khay ảnh") } else { tr!("Mở rộng khay ảnh") }.into()))
        .items_center()
        .pt(px(8.0))
        .pb(px(6.0))
        .child(view().w(px(36.0)).h(px(4.0)).rounded(px(2.0)).bg(move || theme().muted_foreground.opacity(0.4)));
    let refused = conversation.clone();
    let bar = {
        let conversation = conversation.clone();
        move || send_bar(conversation.clone(), state)
    };
    let panel = view()
        .absolute()
        .inset_0()
        .rounded_t(px(24.0))
        .overflow_hidden()
        .bg(move || theme().card)
        .on_layout(laid_out)
        .pan_values(None, Some(&drag))
        .on_pan_end(released)
        // The list scrolls once the tray is up, and draws it down from its start.
        .sheet_scroll_handoff(true)
        .bind_translate_y(&held(&drag, &full))
        .child(handle)
        .child(others(conversation, state))
        .child(when(move || gallery::access() == Access::Picked, more))
        .child(
            when(|| gallery::access().sees(), move || grid(tray, look))
                .otherwise(move || without(refused.clone(), state)),
        )
        // At the edge of the screen, wherever the tray stands.
        .child(
            view()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .pointer_events(PointerEvents::BoxNone)
                .bind_translate_y(&held(&drag, &rest).mul(-1.0))
                .child(when(move || tray.any(), bar)),
        );
    view().absolute().inset_0().overflow_hidden().pointer_events(PointerEvents::BoxNone).child(panel)
}

/// What can be sent besides pictures and videos.
fn others(conversation: SharedString, state: Composer) -> impl IntoElement {
    let choice = |icon: &'static str, label: &'static str, on_press: Box<dyn Fn()>| {
        button()
            .on_press(on_press)
            .accessibility_label(label)
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .h(px(40.0))
            .pl(px(12.0))
            .pr(px(16.0))
            .rounded(px(20.0))
            .bg(move || theme().accent)
            .active(|s| s.opacity(0.6))
            .child(ui::icon(icon, 20.0).text_color(move || theme().primary))
            .child(text(label).text_sm().font_weight(FontWeight::MEDIUM).text_color(move || theme().foreground))
    };
    let page = |route: fn(String) -> Route| {
        let conversation = conversation.to_string();
        Box::new(move || {
            state.tray.open.set(false);
            nav::push(route(conversation.clone()));
        })
    };
    let for_file = conversation.clone();
    let file = Box::new(move || drop(spawn(attach(for_file.clone(), state, What::File))));
    let saved = state.is_saved.get_untracked();
    let mut row = view().flex_row().gap_2().px_3().child(choice(icons::FILE_TEXT, "File", file));
    if round::AVAILABLE {
        let start = Box::new(move || {
            batch(|| {
                state.tray.open.set(false);
                state.rounding.set(true);
            });
        });
        row = row.child(choice(icons::USER_FOCUS_FILL, tr!("Video tròn"), start));
    }
    if nearby::AVAILABLE {
        row = row.child(choice(icons::MAP_PIN_FILL, tr!("Vị trí"), page(Route::SendPlace)));
    }
    row = row.child(choice(icons::IDENTIFICATION_CARD_FILL, tr!("Danh thiếp"), page(Route::SendPerson)));
    if state.is_group.get_untracked() {
        row = row.child(choice(icons::CHECK_CIRCLE_FILL, tr!("Bình chọn"), page(Route::NewPoll)));
    }
    let later = if saved { tr!("Nhắc hẹn") } else { tr!("Hẹn giờ gửi") };
    // The server would have to know the words.
    if !state.is_secret.get_untracked() {
        row = row.child(choice(icons::CLOCK_COUNTDOWN, later, page(|conversation| Route::Schedule(conversation, None))));
    }
    scroll().horizontal().flex_shrink_0().flex_grow(0.0).pb_2().keyboard_taps(KeyboardTaps::Handled).child(row)
}

/// The user lets the app see some pictures only.
fn more() -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .pl_4()
        .pr_2()
        .child(ui::hint(tr!("Bạn chỉ cho Wave xem một số ảnh.")).flex_shrink(1.0))
        .child(ui::text_button(tr!("Chọn thêm"), || drop(spawn(gallery::read(true)))))
}

/// In the place of the pictures the app may not see: the ways to let it, and the
/// system's own chooser, which asks for nothing.
fn without(conversation: SharedString, state: Composer) -> impl IntoElement {
    let of = stored(conversation);
    let pick = move |label: &'static str, what: What| {
        ui::pill_button(label, false, move || drop(spawn(attach(of.get(), state, what))))
    };
    let (access, is_saved, is_secret) = (gallery::access, state.is_saved, state.is_secret);
    view()
        .items_center()
        .gap_3()
        .px_6()
        .pt_4()
        .child(when(move || matches!(access(), Access::Refused | Access::ForGood) && gallery::AVAILABLE, || {
            ui::hint(tr!("Cho phép Wave xem ảnh và video trên máy để chọn ngay tại đây.")).text_center()
        }))
        .child(when(move || access() == Access::Refused, || {
            ui::pill_button(tr!("Cho phép"), true, || drop(spawn(gallery::read(true))))
        }))
        .child(when(move || access() == Access::ForGood && gallery::AVAILABLE, settings_button))
        .child(when(move || access() != Access::Unasked || !gallery::AVAILABLE, move || {
            view()
                .flex_row()
                .flex_wrap()
                .justify_center()
                .gap_2()
                .child(pick(tr!("Chọn ảnh"), What::Pictures))
                .child(pick(tr!("Chọn video"), What::Videos))
                // Notes to oneself have nobody to see a picture once.
                .child(when(move || !is_saved.get() && !is_secret.get(), move || pick(tr!("Ảnh xem một lần"), What::Once)))
        }))
}

fn grid(tray: Tray, look: Memo<Look>) -> impl IntoElement {
    let side = computed(|| ((window().width.0 - GAP * (COLUMNS as f32 - 1.0)) / COLUMNS as f32).floor());
    let count = computed(|| gallery::items().map_or(0, |items| items.len()));
    let row = move |at: Position| {
        // The same row shows others once a picture was taken.
        let shown = computed(move || {
            gallery::items().map_or_else(Vec::new, |items| {
                items.iter().skip(at.index() * COLUMNS).take(COLUMNS).cloned().collect::<Vec<_>>()
            })
        });
        view().flex_row().gap(px(GAP)).pb(px(GAP)).child(each(
            move || shown.get(),
            |item: &Item| item.id,
            move |item, _| cell(item.get_untracked(), side, tray, look),
        ))
    };
    view()
        .flex_1()
        .child(when(move || gallery::items().is_some() && count.get() == 0, || {
            view().items_center().p_6().child(ui::hint(|| {
                if gallery::access() == Access::Picked {
                    tr!("Chưa có ảnh nào được chọn cho Wave xem.")
                } else {
                    tr!("Không có ảnh hay video nào trên máy.")
                }
            }))
        }))
        .child(
            list(move || count.get().div_ceil(COLUMNS), row)
                .estimated_item_size(px(130.0))
                // The last ones are not under the bar that sends.
                .footer(view().h(move || safe_area().bottom + px(84.0)))
                .flex_1(),
        )
}

fn cell(item: Item, side: Memo<f32>, tray: Tray, look: Memo<Look>) -> impl IntoElement {
    gallery::want(&item);
    let id = item.id;
    let place = computed(move || tray.chosen.with(|chosen| chosen.iter().position(|one| one.id == id)));
    let is_chosen = computed(move || place.with(Option::is_some));
    let picture = computed(move || gallery::small(id));
    let length = item.seconds.map(ui::clock);
    let name: SharedString = match &length {
        Some(length) => format!("Video {}, {length}", item.name),
        None => tr!("Ảnh {0}", item.name),
    }
    .into();
    let press = move || {
        let mut full = false;
        tray.chosen.update(|chosen| match chosen.iter().position(|one| one.id == id) {
            Some(at) => drop(chosen.remove(at)),
            None if chosen.len() >= MAX => full = true,
            None => chosen.push(item.clone()),
        });
        haptic(if full { Haptic::Notification(HapticNotification::Warning) } else { Haptic::Selection });
    };
    button()
        .on_press(press)
        .accessibility_label(move || {
            Some(if is_chosen.get() { tr!("{name}, đang chọn", name).into() } else { name.clone() })
        })
        .size(move || px(side.get()))
        .overflow_hidden()
        .bg(move || theme().accent)
        .child(when(
            move || picture.with(Option::is_some),
            move || {
                image(move || picture.get().unwrap_or_default())
                    .size_full()
                    .object_fit(ResizeMode::Cover)
                    .transition_transform()
                    .style_with(move |s| {
                        if is_chosen.get() { s.scale(0.84).rounded(px(16.0)) } else { s.scale(1.0) }
                    })
            },
        ))
        .children(length.map(|length| {
            view()
                .absolute()
                .left(px(6.0))
                .bottom(px(6.0))
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(8.0))
                .bg(rgb(0x0000_0000).opacity(0.55))
                .child(text(length).text_size(px(12.0)).text_color(rgb(0x00ff_ffff)))
        }))
        .child(
            view()
                .absolute()
                .top(px(6.0))
                .right(px(6.0))
                .size(px(24.0))
                .rounded(px(12.0))
                .items_center()
                .justify_center()
                .border_2()
                .border_color(rgb(0x00ff_ffff))
                .bg(move || {
                    if is_chosen.get() { look.get().strong() } else { AdaptiveColor::from(rgb(0x0000_0000)).opacity(0.25) }
                })
                .child(
                    text(move || place.get().map(|at| (at + 1).to_string()).unwrap_or_default())
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(0x00ff_ffff)),
                ),
        )
}

/// Sends what is chosen, also while the tray hides the message field.
fn send_bar(conversation: SharedString, state: Composer) -> impl IntoElement {
    let Composer { look, tray, is_saved, is_secret, .. } = state;
    let count = computed(move || tray.chosen.with(Vec::len));
    let once = move || !is_saved.get() && !is_secret.get() && tray.chosen.with(|chosen| can_be_once(chosen));
    // One that moves would come out still.
    let one = move || tray.chosen.with(|chosen| can_be_once(chosen) && chosen[0].mime != "image/gif");
    let label = move || {
        let count = count.get();
        if count >= MAX { tr!("Gửi {count} (tối đa)", count) } else { tr!("Gửi {count}", count) }
    };
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .px_3()
        .pt_2()
        .pb_safe_area_plus(px(10.0))
        .child(when(one, {
            let conversation = conversation.clone();
            move || {
                let conversation = conversation.clone();
                view().rounded(px(24.0)).shadow_md().child(ui::round_button(icons::PENCIL_SIMPLE, tr!("Chỉnh sửa ảnh"), move || {
                    change(conversation.clone(), state);
                }))
            }
        }))
        .child(when(once, move || {
            view()
                .rounded(px(24.0))
                .shadow_md()
                .child(ui::chip(tr!("Xem một lần"), move || tray.once.get(), move || tray.once.update(|once| *once = !*once)))
        }))
        .child(view().flex_1())
        .child(
            button()
                .on_press(move || tray.send(&conversation, String::new(), false, state))
                .accessibility_label(move || Some(label().into()))
                .flex_row()
                .items_center()
                .gap_2()
                .h(px(48.0))
                .px(px(20.0))
                .rounded(px(24.0))
                .shadow_md()
                .bg_linear_to_br()
                .gradient_from(move || look.get().from())
                .gradient_to(move || look.get().to())
                .active(|s| s.opacity(0.7))
                .child(text(label).text_size(px(16.0)).font_weight(FontWeight::SEMIBOLD).text_color(ui::on_wave))
                .child(ui::icon(icons::PAPER_PLANE_RIGHT_FILL, 20.0).text_color(ui::on_wave)),
        )
}

/// Over the message field while the tray is closed: what goes with the message.
pub(super) fn waiting(tray: Tray) -> impl IntoElement {
    when(move || tray.any() && !tray.open.get(), move || {
        super::strip(view())
            .flex_row()
            .items_center()
            .pl_2()
            .pr_1()
            .child(
                view().flex_1().items_start().child(ui::text_button(
                    move || tr!("Đã chọn {0} ảnh, video", tray.chosen.with(Vec::len)),
                    move || tray.toggle(),
                )),
            )
            .child(ui::icon_button(icons::X, tr!("Bỏ chọn ảnh"), move || tray.clear()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tray_goes_where_it_is_thrown() {
        // 700 high, and 400 under its top while it rests.
        let settle = |at, speed, from| settle(at, speed, from, 400.0, 700.0);
        assert_eq!(settle(380.0, -900.0, 400.0), Some(0.0));
        assert_eq!(settle(150.0, 0.0, 400.0), Some(0.0));
        assert_eq!(settle(300.0, 0.0, 400.0), Some(400.0));
        assert_eq!(settle(90.0, 900.0, 0.0), Some(400.0));
        assert_eq!(settle(420.0, 900.0, 400.0), None);
        assert_eq!(settle(450.0, 0.0, 400.0), Some(400.0));
        assert_eq!(settle(600.0, 0.0, 400.0), None);
    }
}
