//! Snaps: the way to them from the feed, and the page that shows them on a pile,
//! or all in a grid.

mod camera;
mod take;
mod viewers;

pub(crate) use take::take_snap;
pub(crate) use viewers::snap_viewers;

use std::time::Duration;

use nsh_base::{alert_dialog, button, theme};
use nsh_core::{
    element::{NavPage, Position},
    platform::Lifecycle,
    prelude::*,
};

use super::wall::chat_with;
use crate::{
    chat, icons,
    media::{self, File},
    nav::{self, Route},
    report, session, snaps,
    supabase::snaps::Snap,
    ui,
};

/// What one press answers. The server takes any.
const REACTIONS: [&str; 6] = ["💛", "🔥", "😍", "😂", "😮", "😢"];
/// Around a picture, and under it for who sent it.
const EDGE: f32 = 12.0;
const UNDER: f32 = 84.0;
/// What is under the pictures. Always as high, or they would move when it
/// changes: what needs more room reaches over them.
const BAR: f32 = 120.0;
const COLUMNS: u32 = 3;
/// So much of the pile shows above the picture on top.
const PEEK: f32 = 28.0;
/// How many of the pile are there, with the one on top. The last is not seen yet.
const DEEP: usize = 4;
/// How a picture lies under the one on top, in degrees.
const ASKEW: [f32; 4] = [4.0, -5.0, 3.0, -3.5];
/// This fast, in points a second, a short drag is enough.
const FLICK: f32 = 500.0;
/// One that only passes by was not looked at.
const LOOK: Duration = Duration::from_millis(300);

type Problem = Signal<Option<&'static str>>;

/// On the feed: what is new, and the camera.
pub(super) fn entry() -> impl IntoElement {
    let words = move || match snaps::unseen() {
        0 => "Chụp và gửi ngay cho bạn bè".to_owned(),
        new => format!("{new} ảnh mới"),
    };
    let latest = computed(|| snaps::from_friends(3).into_iter().map(as_sent).collect::<Vec<_>>());
    ui::card()
        .flex_row()
        .items_center()
        .gap_3()
        .px(px(14.0))
        .py(px(12.0))
        .child(
            button()
                .on_press(|| nav::push(Route::Snaps))
                .accessibility_label(move || Some(SharedString::from(format!("Ảnh nhanh: {}", words()))))
                .flex_1()
                .flex_row()
                .items_center()
                .gap_3()
                .active(|s| s.opacity(0.6))
                .child(dynamic(move || {
                    let latest = latest.get();
                    if !latest.is_empty() {
                        return small_pile(&latest).into_element();
                    }
                    view()
                        .size(px(52.0))
                        .rounded(px(18.0))
                        .items_center()
                        .justify_center()
                        .bg(move || theme().accent)
                        .child(ui::icon(icons::IMAGE_SQUARE, 26.0).text_color(move || theme().primary))
                        .into_element()
                }))
                .child(
                    view()
                        .flex_1()
                        .child(
                            text("Ảnh nhanh")
                                .text_size(px(16.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().card_foreground),
                        )
                        .child(ui::hint(words).number_of_lines(1).text_color(move || {
                            if snaps::unseen() > 0 { theme().primary } else { theme().muted_foreground }
                        })),
                ),
        )
        .child(ui::round_button(icons::CAMERA_FILL, "Chụp ảnh nhanh", || nav::push(Route::TakeSnap)))
}

fn small_pile(latest: &[Snap]) -> View {
    // The first of them is on top, so it comes last.
    view().size(px(56.0)).children(latest.iter().zip([0.0_f32, -10.0, 9.0]).rev().map(|(one, askew)| {
        view()
            .absolute()
            .inset(px(4.0))
            .rounded(px(15.0))
            .overflow_hidden()
            .border_2()
            .border_color(move || theme().card)
            .bg(move || theme().accent)
            .rotate(radians(f32::to_radians(askew)))
            .child(picture(one).w_full().h_full())
            .into_element()
    }))
}

/// How far the pile beside the conversations can be drawn, until it is gone.
const GONE: f32 = 120.0;

/// Beside the conversations: a pile that looks out from the edge of the screen. A
/// press opens it, and a drag to the edge puts it away.
pub(super) fn beside_chats() -> impl IntoElement {
    // The server's events bring them too, but may be late.
    if !untracked(snaps::loaded) {
        spawn(async {
            if let Err(problem) = snaps::refresh().await {
                log::warn!("the snaps are not known: {problem:?}");
            }
        });
    }
    let latest = computed(|| snaps::beside_chats(2).into_iter().map(as_sent).collect::<Vec<_>>());
    let label = || match snaps::unseen() {
        0 => "Xem ảnh nhanh".to_owned(),
        new => format!("Xem ảnh nhanh, {new} ảnh mới"),
    };
    let tile = |one: &Snap, askew: f32| {
        view()
            .absolute()
            .size(px(96.0))
            .rounded(px(30.0))
            .shadow_md()
            .bg(move || theme().accent)
            .rotate(radians(askew.to_radians()))
            .child(view().w_full().h_full().rounded(px(30.0)).overflow_hidden().child(picture(one).w_full().h_full()))
    };
    when(
        move || latest.with(|latest| !latest.is_empty()),
        move || {
            let x = animated_value(0.0);
            let released = move |pan: &PanEvent| {
                let moved = pan.value_x.unwrap_or(pan.translation.x.0);
                if !pan.cancelled && (moved > GONE / 4.0 || pan.velocity_x > FLICK) {
                    let end = x.timing(GONE, 160.0, Easing::EaseOut);
                    spawn(async move {
                        end.await;
                        snaps::put_away();
                    });
                } else {
                    drop(x.spring(0.0, Spring::new(300.0).damping_ratio(1.0)));
                }
            };
            view()
                .absolute()
                .right(px(-34.0))
                .bottom(px(30.0))
                .pan_activation(PanActivation::default().direction(PanDirection::Right))
                .pan_values(Some(&x), None)
                .on_pan_end(released)
                .bind_translate_x(&x.interpolate(&[0.0, GONE], &[0.0, GONE]))
                .child(
                    button()
                        .on_press(|| nav::push(Route::Snaps))
                        .accessibility_label(move || Some(SharedString::from(label())))
                        .w(px(116.0))
                        .h(px(104.0))
                        .active(|s| s.scale(0.94))
                        .child(dynamic(move || {
                            let latest = latest.get();
                            view()
                                .size_full()
                                .child(latest.get(1).map(|one| tile(one, -16.0).left(px(0.0)).top(px(8.0)).scale(0.86)))
                                .child(latest.first().map(|one| tile(one, -9.0).left(px(20.0)).top(px(4.0))))
                        })),
                )
        },
    )
}

/// Without what changes later, so that nothing is made again when it is seen, or
/// gets a reaction.
fn as_sent(one: Snap) -> Snap {
    Snap { seen: true, reaction: None, people: 0, views: 0, reactions: Vec::new(), ..one }
}

/// The picture of a snap, cut to the shape it is given.
fn picture(one: &Snap) -> nsh_core::element::Image {
    let file = one.file();
    media::want(&file);
    image(move || match media::file(&file) {
        File::Here(path) => path,
        _ => String::new(),
    })
    .object_fit(ResizeMode::Cover)
}

pub(crate) fn shown() -> NavPage {
    let (loading, busy, error) = (signal(false), signal(false), signal(None::<&'static str>));
    let top = Pile::new();
    let held = top.held;
    let grid = signal(false);
    let owner = Owner::current();
    let load = move || {
        owner.run(|| {
            ui::attempt(loading, error, async {
                snaps::refresh().await?;
                // Deleted: not to be waited for.
                if untracked(snaps::asked_is_unknown) {
                    snaps::ask_for("");
                }
                Ok(())
            });
        });
    };
    load();
    let older = move || {
        owner.run(|| {
            // Asked again as the user goes on, so a failure is not worth words.
            spawn(async {
                if let Err(problem) = snaps::load_older().await {
                    log::warn!("older snaps were not loaded: {problem:?}");
                }
            });
        });
    };
    // Before the user gets to the last.
    let near_the_end = computed(move || top.current.get() + 2 * DEEP > snaps::count());
    effect(move || {
        if near_the_end.get() {
            older();
        }
    });
    let looked_at = computed(move || {
        let looks = lifecycle() == Lifecycle::Active && !grid.get() && nav::routes().last() == Some(&Route::Snaps);
        Some(held.get()).filter(|id| looks && !id.is_empty())
    });
    effect(move || {
        if let Some(id) = looked_at.get() {
            spawn(async move {
                timer(LOOK).await;
                if looked_at.get_untracked().as_ref() == Some(&id) {
                    snaps::see(&id);
                }
            });
        }
    });
    let ids = computed(snaps::ids);
    effect(move || {
        let ids = ids.get();
        let (id, was) = (held.get_untracked(), top.current.get_untracked());
        // Gone: the one that took its place.
        let at = ids.iter().position(|one| *one == id).unwrap_or(was.min(ids.len().saturating_sub(1)));
        if at != was || ids.get(at) != Some(&id) {
            top.go(at);
        }
    });
    effect(move || {
        if let Some(at) = snaps::take_asked() {
            grid.set(false);
            top.go(at);
        } else if snaps::asked_is_unknown() {
            // A press on the widget may be ahead of what the app knows.
            load();
        }
    });
    cleanup(|| snaps::ask_for(""));
    let actions = move || {
        view()
            .flex_row()
            .items_center()
            .child(when(
                move || snaps::count() > 0,
                move || ui::icon_button(icons::SQUARES_FOUR, "Xem tất cả", move || grid.update(|grid| *grid = !*grid)),
            ))
            .child(ui::icon_button(icons::CAMERA_FILL, "Chụp ảnh nhanh", || nav::push(Route::TakeSnap)))
    };
    on_back_press(move || {
        let back = grid.get_untracked() && nav::is_on_top(&Route::Snaps);
        if back {
            grid.set(false);
        }
        back
    });
    // Only this: what is made again loses the answer that is being written.
    let empty = computed(|| snaps::count() == 0);
    ui::titled_page("Ảnh nhanh").header_right(actions()).child(
        view().flex_1().bg(move || theme().background).child(dynamic(move || {
            if empty.get() {
                return nothing(loading, error, load).into_element();
            }
            if grid.get() {
                return all(top, grid, older).into_element();
            }
            view().flex_1().child(pile(top)).child(bar(held, busy, error, owner)).into_element()
        })),
    )
}

fn nothing(loading: Signal<bool>, error: Problem, load: impl Fn() + Clone + 'static) -> impl IntoElement {
    ui::scroll_body(
        view()
            .items_center()
            .child(ui::error_line(error))
            .child(when(
                move || error.get().is_some() && !loading.get(),
                move || ui::text_button("Thử lại", load.clone()),
            ))
            .child(when(
                move || error.get().is_none(),
                move || {
                    ui::hint(move || {
                        if snaps::loaded() {
                            "Chụp một ảnh, bạn bè thấy ngay trên màn hình chính của họ nếu có widget Wave."
                        } else {
                            "Đang tải…"
                        }
                    })
                    .text_center()
                },
            ))
            .child(when(snaps::loaded, || {
                view()
                    .gap_2()
                    .child(ui::pill_button("Chụp ảnh nhanh", true, || nav::push(Route::TakeSnap)))
                    .child(add_widget())
            })),
    )
}

fn add_widget() -> View {
    let offered = snaps::can_add_widget();
    view().child(offered.then(|| ui::text_button("Thêm widget ra màn hình chính", snaps::add_widget)))
}

/// The pictures on one pile, the newest on top.
#[derive(Clone, Copy)]
struct Pile {
    /// The one on top, and where it is: others come and go before it.
    held: Signal<String>,
    current: Signal<usize>,
    /// How far the pile was dragged to the left, below zero: a step for each
    /// picture that is off it.
    x: AnimatedValue,
    /// So far goes a picture to be off the screen.
    step: Signal<f32>,
}

impl Pile {
    fn new() -> Self {
        Self { held: signal(String::new()), current: signal(0), x: animated_value(0.0), step: signal(0.0) }
    }

    fn turn(self, at: usize) {
        batch(|| {
            self.held.set(untracked(|| snaps::at(at)).map(|one| one.id).unwrap_or_default());
            self.current.set(at);
        });
    }

    #[allow(clippy::cast_precision_loss)]
    fn rest(self) -> f32 {
        -(self.current.get_untracked() as f32) * self.step.get_untracked()
    }

    /// Straight there.
    fn go(self, at: usize) {
        self.turn(at);
        self.x.set(self.rest());
    }

    /// There, or back to where it was, as if thrown.
    fn slide(self, at: usize, speed: f32) {
        if at != self.current.get_untracked() {
            haptic(Haptic::Impact(HapticImpact::Light));
            self.turn(at);
        }
        if reduce_motion() {
            self.x.set(self.rest());
        } else {
            let mut spring = Spring::new(220.0).damping_ratio(1.0);
            spring.velocity = Some(speed);
            drop(self.x.spring(self.rest(), spring));
        }
    }

    fn next(self) {
        let next = self.current.get_untracked() + 1;
        if next < untracked(snaps::count) {
            self.slide(next, 0.0);
        }
    }

    fn released(self, pan: &PanEvent) {
        let (at, step) = (self.current.get_untracked(), self.step.get_untracked());
        let moved = pan.value_x.map_or(pan.translation.x.0, |x| x - self.rest());
        let speed = if pan.cancelled { 0.0 } else { pan.velocity_x };
        let to = match thrown(moved, speed, step) {
            Throw::Off => (at + 1).min(untracked(snaps::count).saturating_sub(1)),
            Throw::Back => at.saturating_sub(1),
            Throw::Stay => at,
        };
        self.slide(to, speed);
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Throw {
    /// The one on top goes off the pile.
    Off,
    /// The one before comes back onto it.
    Back,
    Stay,
}

/// What a drag that ends `moved` from where the pile rests, at `speed`, does.
fn thrown(moved: f32, speed: f32, step: f32) -> Throw {
    // A finger that turns round at the end changed its mind.
    let far = moved.abs() > step * 0.25 && speed * moved.signum() > -FLICK;
    let quick = speed.abs() > FLICK && speed * moved > 0.0;
    match (far || quick, moved < 0.0) {
        (false, _) => Throw::Stay,
        (true, true) => Throw::Off,
        (true, false) => Throw::Back,
    }
}

/// The pile, and who sent what is on top of it.
fn pile(pile: Pile) -> impl IntoElement {
    let size = signal((0.0_f32, 0.0_f32));
    // As many as are seen, and what just left. The last of them is on top.
    let cards = computed(move || {
        let current = pile.current.get();
        let from = current.saturating_sub(2);
        let near = snaps::ids().into_iter().enumerate().skip(from).take(current - from + DEEP);
        let mut near: Vec<_> = near.collect();
        near.reverse();
        near
    });
    let on_top = computed(move || snaps::at(pile.current.get()).map(as_sent));
    view()
        .flex_1()
        .items_center()
        .justify_center()
        .on_layout(move |bounds: &Bounds<Points>| {
            let new = (bounds.size.width.0, bounds.size.height.0);
            if size.get_untracked() != new {
                batch(|| {
                    pile.step.set(new.0 * 1.15);
                    size.set(new);
                });
                pile.x.set(pile.rest());
            }
        })
        .pan_activation(PanActivation { active_offset_x: Some(px(10.0)), fail_offset_y: Some(px(24.0)), ..PanActivation::default() })
        .pan_values(Some(&pile.x), None)
        .on_pan_start(|_: &PanEvent| dismiss_keyboard())
        .on_pan_end(move |pan: &PanEvent| pile.released(pan))
        .child(dynamic(move || {
            let (width, height) = size.get();
            let side = (width - 2.0 * EDGE - PEEK).min(height - UNDER - PEEK);
            if side <= 0.0 {
                return view().into_element();
            }
            view()
                .size(px(side))
                .child(each(
                    move || cards.get(),
                    // One that moved within the pile lies differently.
                    |card: &(usize, String)| card.clone(),
                    move |card, _| card_at(card.get_untracked().0, pile, side),
                ))
                .into_element()
        }))
        .child(view().h(px(UNDER - PEEK)).justify_end().child(dynamic(move || match on_top.get() {
            Some(one) => sender(&one).into_element(),
            None => view().into_element(),
        })))
}

/// A picture by its place in the pile: on top it lies straight, under others a bit
/// askew, and it leaves to the left.
fn card_at(at: usize, pile: Pile, side: f32) -> impl IntoElement {
    let step = pile.step.get_untracked();
    #[allow(clippy::cast_precision_loss)]
    let depth = pile.x.add(at as f32 * step);
    let askew = ASKEW[at % ASKEW.len()];
    let steps = [-step, 0.0, step, 2.0 * step, 3.0 * step];
    let below = move || at != pile.current.get();
    let one = computed(move || snaps::at(at).map(as_sent));
    view()
        .absolute()
        .inset_0()
        .size(px(side))
        .accessibility_elements_hidden(below)
        .bind_translate_x(&depth.interpolate(&steps, &[-step, 0.0, 0.0, 0.0, 0.0]))
        .bind_translate_y(&depth.interpolate(&steps, &[0.0, 0.0, -PEEK * 0.5, -PEEK, -PEEK]))
        .bind_rotate(&depth.interpolate(&steps, &[-14.0, 0.0, askew, -askew, askew]))
        .bind_scale(&depth.interpolate(&steps, &[1.0, 1.0, 0.95, 0.9, 0.86]))
        .bind_opacity(&depth.interpolate(&steps, &[1.0, 1.0, 1.0, 1.0, 0.0]))
        .child(button().on_press(move || pile.next()).size(px(side)).child(dynamic(move || match one.get() {
            Some(one) => print(one).into_element(),
            None => view().into_element(),
        })))
}

/// Who it is from, for the user.
fn whose(one: &Snap) -> String {
    if one.author_id == untracked(session::user_id) { "Bạn".to_owned() } else { untracked(|| snaps::author(one)) }
}

fn print(one: Snap) -> impl IntoElement {
    let file = one.file();
    let state = computed(move || match media::file(&file) {
        File::Here(_) => "",
        File::Loading => "Đang tải ảnh…",
        File::Failed => "Không tải được ảnh.",
    });
    let name = whose(&one);
    let label = if one.body.is_empty() { format!("Ảnh của {name}") } else { format!("Ảnh của {name}: {}", one.body) };
    let words = one.body.clone();
    view()
        .w_full()
        .h_full()
        .rounded(px(44.0))
        .overflow_hidden()
        .items_center()
        .justify_center()
        // One is told from the other by it.
        .border(px(4.0))
        .border_color(move || theme().card)
        .bg(move || theme().muted)
        .child(ui::hint(move || state.get()))
        .child(picture(&one).label(label).absolute().inset_0().w_full().h_full())
        .child((!words.is_empty()).then(|| {
            view().absolute().left_0().right_0().bottom(px(18.0)).px_4().items_center().child(
                view().px(px(16.0)).py(px(8.0)).rounded(px(22.0)).bg(rgba(0x0000_0099)).child(
                    text(words)
                        .text_center()
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(0x00ff_ffff)),
                ),
            )
        }))
}

fn sender(one: &Snap) -> impl IntoElement + use<> {
    // The initial is of who it is, not of what is beside it.
    let (face, user) = (untracked(|| snaps::author(one)), one.author_id.clone());
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .pt(px(14.0))
        .child(ui::small_avatar(move || face.clone(), move || Some(user.clone()), 32.0))
        .child(
            text(whose(one))
                .number_of_lines(1)
                .text_size(px(17.0))
                .font_weight(FontWeight::BOLD)
                .text_color(move || theme().foreground),
        )
        .child(ui::hint(ui::moment(&one.created_at)))
}

fn all(pile: Pile, grid: Signal<bool>, older: impl Fn() + 'static) -> impl IntoElement {
    let cell = move |at: Position| {
        let one = computed(move || snaps::at(at.index()));
        dynamic(move || {
            let Some(one) = one.get() else {
                return view().into_element();
            };
            let mine = one.author_id == session::user_id();
            let name = if mine { "bạn".to_owned() } else { snaps::author(&one) };
            button()
                .accessibility_label(format!("Ảnh của {name}, {}", ui::moment(&one.created_at)))
                .on_press(move || {
                    pile.go(at.index());
                    grid.set(false);
                })
                .w_full()
                .aspect_ratio(1.0)
                .rounded(px(18.0))
                .overflow_hidden()
                .border_2()
                .border_color(move || if one.seen { theme().background } else { theme().primary })
                .bg(move || theme().muted)
                .active(|s| s.opacity(0.6))
                .child(picture(&one).w_full().h_full())
                .into_element()
        })
    };
    list(snaps::count, cell)
        .key_at(|index| untracked(|| snaps::at(index)).map(|one| one.id))
        .columns(COLUMNS)
        .column_gap(px(4.0))
        .row_gap(px(4.0))
        .content_padding(px(EDGE))
        .estimated_item_size(px(120.0))
        .on_load_more(older)
        .footer(view().items_center().py_4().child(add_widget()))
        .flex_1()
}

/// What can be done with the one that shows.
fn bar(held: Signal<String>, busy: Signal<bool>, error: Problem, page: Owner) -> impl IntoElement {
    let whose = computed(move || snaps::one(&held.get()).map(|one| (one.id, one.author_id)));
    view()
        // Moved, not made smaller: the pictures keep their size.
        .bottom(move || px(keyboard_height().0))
        .pb_safe_area_plus(px(10.0))
        .child(view().h(px(BAR)).justify_end().child(view().bg(move || theme().background).child(dynamic(move || {
            // Over what it is about.
            view().px_4().child(error.get().map(|_| ui::error_line(error)))
        })).child(dynamic(move || match whose.get() {
            Some((id, author)) if author == session::user_id() => own(id, busy, error, page).into_element(),
            Some((id, author)) => theirs(id, author, busy, error, page).into_element(),
            None => view().into_element(),
        }))))
}

fn own(id: String, busy: Signal<bool>, error: Problem, page: Owner) -> impl IntoElement {
    let of = id.clone();
    let words = move || {
        snaps::one(&of).map(|one| {
            let given: String = one.reactions.iter().take(8).map(String::as_str).collect();
            format!("{}/{} người đã xem {given}", one.views, one.people).trim_end().to_owned()
        })
        .unwrap_or_default()
    };
    let viewers = id.clone();
    view()
        .flex_row()
        .items_center()
        .justify_center()
        .h(px(BAR))
        .child(ui::text_button(words, move || nav::push(Route::SnapViewers(viewers.clone()))))
        .child(ui::icon_button(icons::TRASH, "Xóa ảnh này", move || {
            let id = id.clone();
            page.run(|| {
                ui::attempt(busy, error, async move {
                    let Some(one) = untracked(|| snaps::one(&id)) else {
                        return Ok(());
                    };
                    if ui::confirm("Xóa ảnh này? Bạn bè cũng không xem được nữa.", "Xóa").await {
                        snaps::delete(&one).await?;
                    }
                    Ok(())
                });
            });
        }))
}

fn theirs(id: String, author: String, busy: Signal<bool>, error: Problem, page: Owner) -> impl IntoElement {
    let words = signal(String::new());
    let answered = signal(false);
    let (of, asked) = (id.clone(), id.clone());
    let given = computed(move || snaps::one(&of).and_then(|one| one.reaction));
    let faces = REACTIONS.map(move |emoji| {
        let id = asked.clone();
        let chosen = computed(move || given.with(|given| given.as_deref() == Some(emoji)));
        button()
            .accessibility_label(move || {
                Some(SharedString::from(format!("Thả {emoji}{}", if chosen.get() { ", đang chọn" } else { "" })))
            })
            .on_press(move || {
                haptic(Haptic::Impact(HapticImpact::Light));
                let id = id.clone();
                page.run(|| {
                    ui::attempt(busy, error, async move { snaps::react(&id, emoji).await });
                });
            })
            .size(px(46.0))
            .rounded(px(23.0))
            .items_center()
            .justify_center()
            .bg(move || if chosen.get() { theme().accent } else { theme().background })
            .active(|s| s.scale(1.25))
            .child(text(emoji).text_size(px(26.0)))
    });
    let send = {
        let (id, author) = (id.clone(), author.clone());
        move || {
            let (id, author) = (id.clone(), author.clone());
            let said = words.get_untracked().trim().to_owned();
            if said.is_empty() {
                return;
            }
            dismiss_keyboard();
            ui::attempt(busy, error, async move {
                let conversation = chat_with(&author).await?;
                if let Some(one) = untracked(|| snaps::one(&id)) {
                    chat::answer_snap(&conversation, &one.file(), &said);
                    words.set(String::new());
                    answered.set(true);
                }
                Ok(())
            });
        }
    };
    let more = move || {
        let (id, author) = (id.clone(), author.clone());
        page.run(|| {
            ui::attempt(busy, error, async move {
                let sheet = alert_dialog()
                    .title("Ảnh nhanh")
                    .action_sheet()
                    .action("chat", "Mở cuộc trò chuyện")
                    .action("report", "Báo cáo ảnh");
                let answer = sheet.cancel("cancel", "Hủy").show().await.ok().and_then(|answer| answer.action);
                match answer.as_deref() {
                    Some("chat") => nav::open_room(&chat_with(&author).await?),
                    Some("report") => report::ask_post(&author, &id, "Báo cáo ảnh này vì").await?,
                    _ => {}
                }
                Ok(())
            });
        });
    };
    view()
        .child(when(move || answered.get(), || {
            view().items_center().pb_1().child(ui::hint("Đã gửi vào cuộc trò chuyện."))
        }))
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_center()
                .children(faces)
                .child(ui::icon_button(icons::DOTS_THREE, "Tùy chọn ảnh", more)),
        )
        .child(view().px_3().pt_1().child(
            ui::bar()
                .child(view().flex_1().child(
                    ui::bar_field("Trả lời bằng tin nhắn…", words)
                        .max_length(u32::try_from(chat::MAX_LENGTH).unwrap_or(u32::MAX))
                        .max_h(px(96.0)),
                ))
                .child(ui::round_button(icons::PAPER_PLANE_RIGHT_FILL, "Gửi trả lời", send)),
        ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_throw_goes_where_the_finger_went() {
        let thrown = |moved, speed| thrown(moved, speed, 400.0);
        assert_eq!([thrown(-120.0, 0.0), thrown(120.0, 0.0), thrown(60.0, 0.0)], [Throw::Off, Throw::Back, Throw::Stay]);
        assert_eq!([thrown(-20.0, -900.0), thrown(20.0, 900.0)], [Throw::Off, Throw::Back]);
        // It turned round at the end.
        assert_eq!([thrown(-150.0, 900.0), thrown(20.0, -900.0)], [Throw::Stay, Throw::Stay]);
    }
}
