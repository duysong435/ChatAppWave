//! Taking a snap: the camera, then the picture with a few words and who gets it.

use std::{cell::RefCell, collections::BTreeSet, fs, path::PathBuf, rc::Rc};

use nsh_base::{button, theme};
use nsh_core::{
    element::NavPage,
    geometry::DevicePixels,
    picker::{PickRequest, PickedStatus},
    platform::Lifecycle,
    prelude::*,
};

use super::camera::{self, Ask, Said};
use crate::{
    call, icons,
    media::{self, File, edit},
    nav::{self, Goes, Route},
    pages::friends::settings_button,
    people,
    permit::{self, Need},
    session,
    snaps::{self, Start, leaving},
    supabase::{
        db::{Person, Relation},
        posts::Picture,
    },
    ui,
};

/// The longer side of a picture that was not taken here.
const PICTURE_SIZE: i32 = 1600;
const REFUSED: &str = "Cần quyền camera. Bật trong Cài đặt của máy, hoặc chọn ảnh có sẵn.";
const NO_CAMERA: &str = "Không mở được camera. Có thể ứng dụng khác đang dùng.";
const NOT_KEPT: &str = "Không lưu được ảnh. Có thể máy hết chỗ trống.";

/// The picture that is not sent yet: its file goes with it. The page may go with
/// the whole app, when nothing can be asked of it any more: hence a path.
#[derive(Clone, Default)]
struct Held(Rc<RefCell<Option<PathBuf>>>);

impl Held {
    fn hold(&self, id: &str) {
        self.drop_it();
        *self.0.borrow_mut() = media::place(id);
    }

    fn drop_it(&self) {
        if let Some(path) = self.0.take() {
            let _ = fs::remove_file(path);
        }
    }
}

pub(crate) fn take_snap() -> NavPage {
    let picture = signal(None::<Picture>);
    let words = signal(String::new());
    // Nobody chosen: all friends.
    let chosen = signal(snaps::last_audience());
    // Those chosen are friends no more: that must not make it all friends.
    let nobody = signal(false);
    // It is for one friend, and the next one is not.
    let answers = signal(false);
    let error = signal(None::<&'static str>);
    let (ready, failed) = (signal(false), signal(false));
    // The user was faster than the camera.
    let early = signal(false);
    let page = element_ref();
    let held = Held::default();
    {
        let held = held.clone();
        cleanup(move || held.drop_it());
    }
    media::quiet();
    spawn(async move {
        if !untracked(people::loaded)
            && let Err(problem) = people::refresh().await
        {
            let _ = error.try_set(Some(problem.message()));
        }
    });

    let keep = {
        let held = held.clone();
        move |bytes: &[u8], width: u32, height: u32| {
            // A new id for each, as pictures are cached by their path.
            let id = uuid::Uuid::new_v4().to_string();
            held.hold(&id);
            if !bytes.is_empty() && media::keep(&id, bytes) {
                error.set(None);
                picture.set(Some(Picture { id, width, height }));
            } else {
                error.set(Some(tr!(NOT_KEPT)));
            }
        }
    };
    {
        let keep = keep.clone();
        effect(move || {
            let changed = picture.get().and_then(|shot| edit::take_back(&shot.id));
            if let Some(changed) = changed {
                untracked(|| keep(&changed.bytes, changed.sides.0, changed.sides.1));
            }
        });
    }
    {
        let held = held.clone();
        effect(move || match snaps::take_start() {
            Some(Start::Answer(friend)) => {
                chosen.set(BTreeSet::from([friend]));
                nobody.set(false);
                answers.set(true);
            }
            // Another one is about to be sent: that one stays.
            Some(Start::Back(back)) if picture.with_untracked(Option::is_some) => media::forget(&back.picture.id),
            Some(Start::Back(back)) => {
                held.hold(&back.picture.id);
                answers.set(back.answers);
                chosen.set(back.to.into_iter().flatten().collect());
                nobody.set(false);
                words.set(back.body);
                picture.set(Some(back.picture));
            }
            None => {}
        });
    }
    // Of those chosen the last time. Who is answered may be too new a friend for the
    // list, and the server knows.
    effect(move || {
        if people::loaded() && !answers.get() {
            let friends: BTreeSet<_> = people::all(Relation::Friend).into_iter().map(|friend| friend.profile.id).collect();
            if !chosen.with_untracked(|chosen| chosen.is_subset(&friends)) {
                chosen.update(|chosen| chosen.retain(|id| friends.contains(id)));
                nobody.set(chosen.with_untracked(BTreeSet::is_empty));
            }
        }
    });
    let hear: Rc<dyn Fn(Said)> = {
        let keep = keep.clone();
        Rc::new(move |said| match said {
            // What is still under way when the page closes.
            _ if ready.try_get().is_none() => {}
            // Of a second press on the button.
            Said::Picture { .. } if picture.with_untracked(Option::is_some) => {}
            Said::Ready => {
                ready.set(true);
                failed.set(false);
                if matches!(error.get_untracked(), Some(said) if [REFUSED, NO_CAMERA].map(|of| tr!(of)).contains(&said)) {
                    error.set(None);
                }
            }
            Said::Picture { data, side } => {
                haptic(Haptic::Impact(HapticImpact::Medium));
                keep(&camera::bytes(&data).unwrap_or_default(), side, side);
            }
            Said::Error { name } => {
                log::warn!("snaps: the camera failed: {name}");
                ready.set(false);
                failed.set(true);
                error.set(Some(if name == "NotAllowedError" { tr!(REFUSED) } else { tr!(NO_CAMERA) }));
                if name == "NotAllowedError" {
                    permit::refused(Need::Camera);
                }
            }
        })
    };
    // The camera is only for the app in front, and a call needs it.
    let live = computed(move || {
        picture.with(Option::is_none) && !failed.get() && lifecycle() != Lifecycle::Background && !call::busy()
    });
    effect(move || {
        if !live.get() {
            ready.set(false);
            early.set(false);
        }
    });
    // It may have been allowed in the system's settings meanwhile.
    effect(move || {
        if lifecycle() == Lifecycle::Background {
            failed.set(false);
        }
    });
    let ask = {
        let hear = hear.clone();
        move |what: Ask| {
            if ready.get_untracked() {
                camera::ask(page, &hear, what);
            } else if failed.get_untracked() {
                // Tries again.
                failed.set(false);
            } else if what == Ask::Take {
                early.set(true);
            }
        }
    };
    {
        let ask = ask.clone();
        effect(move || {
            if ready.get() && early.get() {
                early.set(false);
                untracked(|| ask(Ask::Take));
            }
        });
    }
    let choose = move || {
        let keep = keep.clone();
        spawn(async move {
            match pick().await {
                Ok(Some((bytes, width, height))) if picture.try_get().is_some() => keep(&bytes, width, height),
                Ok(_) => {}
                Err(problem) => drop(error.try_set(Some(problem))),
            }
        });
    };
    let again = {
        let held = held.clone();
        move || {
            dismiss_keyboard();
            picture.set(None);
            failed.set(false);
            held.drop_it();
        }
    };
    {
        let again = again.clone();
        on_back_press(move || {
            let back = nav::is_on_top(&Route::TakeSnap) && picture.with_untracked(Option::is_some);
            if back {
                again();
            }
            back
        });
    }
    let send = move || {
        if nobody.get_untracked() {
            return;
        }
        dismiss_keyboard();
        // Its file is not this page's any more. Nor is there one for a second press.
        let (Some(shot), Some(_)) = (picture.get_untracked(), held.0.take()) else {
            return;
        };
        let to = chosen.get_untracked();
        if !answers.get_untracked() {
            snaps::keep_audience(&to);
        }
        let to: Vec<String> = to.into_iter().collect();
        leaving::send(shot, words.get_untracked().trim(), (!to.is_empty()).then_some(to), answers.get_untracked());
        nav::close(&Route::TakeSnap);
    };

    // The last choice is kept, so it is said each time.
    let to = move || {
        if nobody.get() {
            tr!("Chọn người nhận").to_owned()
        } else {
            tr!("Gửi cho {0}", whom(&chosen.get().into_iter().collect::<Vec<_>>()))
        }
    };

    let square = {
        move || {
            let hear = hear.clone();
            view()
                .w_full()
                .aspect_ratio(1.0)
                .rounded(px(44.0))
                .overflow_hidden()
                .bg(move || theme().muted)
                // Until it shows something, the web view is a white sheet.
                .child(when(
                    move || live.get(),
                    move || {
                        permit::asking(Need::Camera);
                        view()
                            .flex_1()
                            .style_when(move || !ready.get(), |s| s.opacity(0.0))
                            .child(camera::view_of(page, hear.clone()))
                    },
                ))
                .child(dynamic(move || match picture.get() {
                    Some(shot) => preview(&shot).into_element(),
                    None => view().into_element(),
                }))
        }
    };
    // Not over a picture, which would be lost.
    let others = when(
        move || picture.with(Option::is_none),
        || ui::icon_button(icons::SQUARES_FOUR, tr!("Ảnh nhanh đã có"), || nav::show(Route::Snaps)),
    );
    ui::titled_page(tr!("Ảnh nhanh mới")).header_right(others).child(ui::scroll_body(
        view()
            .child(square())
            .child(ui::error_line(error))
            // Android asks only so often.
            .child(when(move || error.get() == Some(tr!(REFUSED)), || view().items_center().child(settings_button())))
            .child(dynamic(move || {
                if picture.with(Option::is_none) {
                    let (shoot, flip) = (ask.clone(), ask.clone());
                    return view()
                        .child(shutter(move || ready.get() || failed.get(), choose.clone(), move || shoot(Ask::Take), move || flip(Ask::Flip)))
                        .child(ui::hint(to).text_center())
                        .into_element();
                }
                let (again, send) = (again.clone(), send.clone());
                view()
                    .gap_4()
                    .child(ui::field(tr!("Thêm vài lời…"), words).max_length(snaps::MAX_LENGTH))
                    .child(friends(chosen, nobody))
                    .child(ui::primary_button(
                        to,
                        move || !nobody.get() && !(people::loaded() && people::all(Relation::Friend).is_empty()),
                        send,
                    ))
                    .child(
                        view()
                            .flex_row()
                            .justify_center()
                            .gap_4()
                            .child(ui::text_button(tr!("Chỉnh sửa"), move || {
                                if let Some(shot) = picture.get_untracked() {
                                    nav::push(Route::EditPicture(shot.file(&session::user_id()), Goes::Snap));
                                }
                            }))
                            .child(ui::text_button(tr!("Chụp lại"), again)),
                    )
                    .into_element()
            })),
    ))
}

/// The buttons under the camera.
fn shutter(
    works: impl Fn() -> bool + 'static,
    choose: impl Fn() + 'static,
    shoot: impl Fn() + 'static,
    flip: impl Fn() + 'static,
) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(40.0))
        .py_4()
        .child(ui::round_button(icons::IMAGE_SQUARE, tr!("Chọn ảnh có sẵn"), choose))
        .child(
            button()
                .on_press(shoot)
                .accessibility_label(tr!("Chụp"))
                .size(px(84.0))
                .rounded(px(42.0))
                .items_center()
                .justify_center()
                .border(px(5.0))
                .border_color(move || theme().primary)
                .style_when(move || !works(), |s| s.opacity(0.4))
                .active(|s| s.scale(0.94))
                .child(view().size(px(64.0)).rounded(px(32.0)).bg(move || theme().primary)),
        )
        .child(ui::round_button(icons::CAMERA_ROTATE_FILL, tr!("Đổi camera"), flip))
}

fn preview(shot: &Picture) -> impl IntoElement + use<> {
    let file = shot.file(&session::user_id());
    image(move || match media::file(&file) {
        File::Here(path) => path,
        _ => String::new(),
    })
    .absolute()
    .inset_0()
    .w_full()
    .h_full()
    .object_fit(ResizeMode::Cover)
    .label(tr!("Ảnh sắp gửi"))
}

/// Who gets it, in words (tracked). Nobody chosen: all friends.
pub(super) fn whom(chosen: &[String]) -> String {
    match chosen {
        [] => tr!("mọi bạn bè").to_owned(),
        [one] => people::all(Relation::Friend)
            .into_iter()
            .find(|friend| friend.profile.id == *one)
            .map(|friend| people::nickname(one).unwrap_or(friend.profile.display_name))
            .or_else(|| snaps::author_named(one))
            .unwrap_or_else(|| tr!("1 người").to_owned()),
        some => tr!("{0} người", some.len()),
    }
}

/// All friends, or some of them. `nobody`: until the user chooses.
fn friends(chosen: Signal<BTreeSet<String>>, nobody: Signal<bool>) -> impl IntoElement {
    let list = || people::all(Relation::Friend);
    when(
        move || people::loaded() && list().is_empty(),
        || ui::hint(tr!("Bạn chưa có bạn bè để gửi. Hãy kết bạn trước.")),
    )
    .otherwise(move || {
        view().gap_2().child(ui::section(tr!("Gửi cho"))).child(
            scroll().horizontal().flex_grow(0.0).keyboard_taps(KeyboardTaps::Handled).child(
                view()
                    .flex_row()
                    .gap_2()
                    .child(ui::chip(tr!("Mọi bạn bè"), move || chosen.with(BTreeSet::is_empty) && !nobody.get(), move || {
                        nobody.set(false);
                        chosen.set(BTreeSet::new());
                    }))
                    .child(each(
                        list,
                        |friend: &Person| friend.profile.id.clone(),
                        move |friend, _| {
                            let Person { profile, .. } = friend.get_untracked();
                            let id = profile.id.clone();
                            let name = untracked(|| people::nickname(&id)).unwrap_or(profile.display_name);
                            let of = id.clone();
                            ui::chip(name, move || chosen.with(|chosen| chosen.contains(&of)), move || {
                                nobody.set(false);
                                chosen.update(|chosen| {
                                    if !chosen.remove(&id) {
                                        chosen.insert(id.clone());
                                    }
                                });
                            })
                        },
                    )),
            ),
        )
    })
}

/// `None`: the user chose nothing.
async fn pick() -> Result<Option<(Vec<u8>, u32, u32)>, &'static str> {
    let mut request = PickRequest::new(false, 1);
    request.max_dimension = Some(DevicePixels(PICTURE_SIZE));
    request.quality = Some(percentage(0.85));
    let Some(file) = pick_images(request).await.into_iter().next() else {
        return Ok(None);
    };
    let bytes = file.data.bytes();
    if file.status != PickedStatus::Read || bytes.is_empty() || bytes.len() as u64 > media::MAX_BYTES {
        return Err(tr!("Ảnh không dùng được: rỗng, hoặc lớn hơn 25 MB."));
    }
    let side = |side: DevicePixels| u32::try_from(side.0).unwrap_or(1).clamp(1, 20_000);
    Ok(Some((bytes.to_vec(), side(file.size.width), side(file.size.height))))
}
