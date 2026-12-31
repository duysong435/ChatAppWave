//! Snaps: the way to them from the feed, and the page that shows them one over
//! the other, or all in a grid.

mod camera;
mod take;
mod viewers;

pub(crate) use take::take_snap;
pub(crate) use viewers::snap_viewers;

use nsh_base::{alert_dialog, button, theme};
use nsh_core::{
    Viewability,
    element::{NavPage, Position, ViewableItems},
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

type Problem = Signal<Option<&'static str>>;

/// On the feed: what is new, and the camera.
pub(super) fn entry() -> impl IntoElement {
    let words = move || match snaps::unseen() {
        0 => "Chụp và gửi ngay cho bạn bè".to_owned(),
        new => format!("{new} ảnh mới"),
    };
    let latest = computed(|| {
        let me = session::user_id();
        snaps::all().into_iter().find(|one| one.author_id != me)
    });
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
                    let frame = view()
                        .size(px(52.0))
                        .rounded(px(18.0))
                        .overflow_hidden()
                        .items_center()
                        .justify_center()
                        .bg(move || theme().accent);
                    match latest.get() {
                        Some(one) => frame.child(picture(&one).size(px(52.0))).into_element(),
                        None => frame
                            .child(ui::icon(icons::IMAGE_SQUARE, 26.0).text_color(move || theme().primary))
                            .into_element(),
                    }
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
    let current = signal(0_usize);
    let grid = signal(false);
    let load = move || ui::attempt(loading, error, snaps::refresh());
    load();
    let owner = Owner::current();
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
    let now = computed(move || snaps::at(current.get()));
    effect(move || {
        if let Some(one) = now.get()
            && !grid.get()
            && nav::routes().last() == Some(&Route::Snaps)
        {
            untracked(|| snaps::see(&one.id));
        }
    });
    let pictures = element_ref();
    effect(move || {
        if let Some(at) = snaps::take_asked() {
            batch(|| {
                current.set(at);
                grid.set(false);
            });
            // One that is there already does not follow by itself.
            pictures.scroll_to_index(u32::try_from(at).unwrap_or(0), percentage(0.0), px(0.0), false);
        }
    });
    cleanup(|| snaps::ask_for(""));
    // The last one may be gone.
    effect(move || {
        let count = snaps::count();
        if current.get_untracked() >= count {
            current.set(count.saturating_sub(1));
        }
    });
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
    ui::titled_page("Ảnh nhanh").header_right(actions()).child(
        view().flex_1().bg(move || theme().background).child(dynamic(move || {
            if snaps::count() == 0 {
                return nothing(loading, error, load).into_element();
            }
            if grid.get() {
                return all(current, grid, older).into_element();
            }
            view().flex_1().child(one_by_one(current, pictures, older)).child(bar(now, busy, error, owner)).into_element()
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

/// Each as high as the page, so that a drag goes to the next.
fn one_by_one(current: Signal<usize>, pictures: ElementRef, older: impl Fn() + Copy + 'static) -> impl IntoElement {
    let size = signal((0.0_f32, 0.0_f32));
    let row = move |at: Position| {
        // Not again when it is seen, or gets a reaction.
        let one = computed(move || {
            snaps::at(at.index()).map(|one| Snap {
                seen: true,
                reaction: None,
                people: 0,
                views: 0,
                reactions: Vec::new(),
                ..one
            })
        });
        view().h(move || px(size.get().1)).items_center().justify_center().child(dynamic(move || match one.get() {
            Some(one) => framed(one, size).into_element(),
            None => view().into_element(),
        }))
    };
    view()
        .flex_1()
        .on_layout(move |bounds: &Bounds<Points>| {
            let new = (bounds.size.width.0, bounds.size.height.0);
            if size.get_untracked() != new {
                size.set(new);
            }
        })
        .child(when(
            move || size.get().1 > 0.0,
            move || {
                list(snaps::count, row)
                    .key_at(|index| untracked(|| snaps::at(index)).map(|one| one.id))
                    .estimated_item_size(move || px(size.get().1))
                    .element_ref(&pictures)
                    .initial_scroll_index(current.get_untracked())
                    .paging(true)
                    .scrollbar(false)
                    .keyboard_dismiss_mode(KeyboardDismissMode::OnDrag)
                    // Otherwise a neighbor's edge counts too.
                    .viewability(Viewability { item_visible_threshold: Some(percentage(0.6)), ..Viewability::default() })
                    .on_viewable_items_change(move |items: &ViewableItems| {
                        if let Some((shown, _)) = items.viewable {
                            current.set(shown);
                        }
                    })
                    .on_load_more(older)
                    .flex_1()
            },
        ))
}

fn framed(one: Snap, size: Signal<(f32, f32)>) -> impl IntoElement {
    let side = move || {
        let (width, height) = size.get();
        px((width - 2.0 * EDGE).min(height - UNDER).max(0.0))
    };
    let file = one.file();
    let state = computed(move || match media::file(&file) {
        File::Here(_) => "",
        File::Loading => "Đang tải ảnh…",
        File::Failed => "Không tải được ảnh.",
    });
    let mine = one.author_id == untracked(session::user_id);
    let author = untracked(|| snaps::author(&one));
    // The initial is of who it is, not of what is beside it.
    let face = author.clone();
    let name = if mine { "Bạn".to_owned() } else { author };
    let label = if one.body.is_empty() { format!("Ảnh của {name}") } else { format!("Ảnh của {name}: {}", one.body) };
    let (user, words) = (one.author_id.clone(), one.body.clone());
    view()
        .items_center()
        .child(
            view()
                .w(side)
                .h(side)
                .rounded(px(44.0))
                .overflow_hidden()
                .items_center()
                .justify_center()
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
                })),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .pt(px(14.0))
                .child(ui::small_avatar(move || face.clone(), move || Some(user.clone()), 32.0))
                .child(
                    text(name)
                        .number_of_lines(1)
                        .text_size(px(17.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(move || theme().foreground),
                )
                .child(ui::hint(ui::moment(&one.created_at))),
        )
}

fn all(current: Signal<usize>, grid: Signal<bool>, older: impl Fn() + 'static) -> impl IntoElement {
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
                    batch(|| {
                        current.set(at.index());
                        grid.set(false);
                    });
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
fn bar(now: Memo<Option<Snap>>, busy: Signal<bool>, error: Problem, page: Owner) -> impl IntoElement {
    let whose = computed(move || now.with(|now| now.as_ref().map(|one| (one.id.clone(), one.author_id.clone()))));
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
