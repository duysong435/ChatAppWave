//! The top of a person's page: their cover and face, what can be done with
//! them, and what they say of themselves.

use nsh_base::{alert_dialog, button, theme};
use nsh_core::{
    geometry::DevicePixels,
    picker::PickRequest,
    prelude::*,
};

use super::{Problem, name_of};
use crate::pages::secret;
use crate::{
    about, call, chat, icons,
    language,
    nav::{self, Route},
    people::{self, Change},
    report, session,
    supabase::{
        ApiError,
        db::{self, Relation},
        storage,
    },
    ui,
};

const COVER_HEIGHT: f32 = 160.0;
/// The longer side of a cover as it is sent.
const COVER_SIZE: i32 = 1280;
const FACE: f32 = 104.0;
/// Between the face and the cover it is partly on.
const RING: f32 = 4.0;

pub(super) fn head(user: String, error: Problem) -> impl IntoElement {
    let mine = user == session::user_id();
    let name = {
        let user = user.clone();
        computed(move || {
            let theirs = || about::of(&user).map(|about| about.display_name);
            people::nickname(&user).or_else(theirs).unwrap_or_else(|| name_of(&user))
        })
    };
    let seen = {
        let user = user.clone();
        computed(move || people::last_seen(&user))
    };
    let online = {
        let user = user.clone();
        computed(move || people::is_online(&user))
    };
    let face = user.clone();
    view()
        .bg(move || theme().card)
        .child(cover(user.clone(), mine, error))
        .child(
            // No wider than the face: the button on the cover is beside it.
            view()
                .self_center()
                .mt(px(-(FACE / 2.0 + RING)))
                .p(px(RING))
                .rounded(px(FACE * ui::CORNER + RING))
                .bg(move || theme().card)
                .child(ui::small_avatar(move || name.get(), move || Some(face.clone()), FACE)),
        )
        .child(
            view()
                .items_center()
                .px_4()
                .pt_2()
                .gap_1()
                .child(
                    text(move || name.get())
                        .text_size(px(22.0))
                        .font_weight(FontWeight::BOLD)
                        .text_center()
                        .text_color(move || theme().card_foreground),
                )
                .child(when(
                    move || !mine && seen.with(|seen| !seen.is_empty()),
                    move || {
                        ui::hint(move || seen.get())
                            .text_color(move || if online.get() { theme().primary } else { theme().muted_foreground })
                    },
                )),
        )
        .child(view().p_4().child(if mine { my_buttons().into_element() } else { buttons(user, name, error).into_element() }))
}

/// The cover, or the brand's colors in its place.
fn cover(user: String, mine: bool, error: Problem) -> View {
    let path = computed(move || about::of(&user).and_then(|about| about.cover_path));
    let busy = signal(false);
    ui::wave(view())
        .h(px(COVER_HEIGHT))
        .overflow_hidden()
        .child(when(
            move || path.with(Option::is_some),
            move || {
                image(move || storage::picture_url(&path.get().unwrap_or_default()))
                    .absolute()
                    .inset_0()
                    .w_full()
                    .h_full()
                    .object_fit(ResizeMode::Cover)
            },
        ))
        .child(mine.then(|| {
            view().absolute().right(px(12.0)).bottom(px(12.0)).child(ui::round_button(
                icons::CAMERA_FILL,
                tr!("Đổi ảnh bìa"),
                move || ui::attempt(busy, error, change_cover(path.get_untracked().is_some())),
            ))
        }))
}

async fn change_cover(has_one: bool) -> Result<(), ApiError> {
    if has_one {
        let sheet = alert_dialog()
            .title(tr!("Ảnh bìa"))
            .action_sheet()
            .action("choose", tr!("Chọn ảnh khác"))
            .destructive("none", tr!("Gỡ ảnh bìa"))
            .cancel("cancel", tr!("Hủy"));
        match sheet.show().await.ok().and_then(|answer| answer.action).as_deref() {
            Some("choose") => {}
            Some("none") => return about::set_cover(None).await,
            _ => return Ok(()),
        }
    }
    let mut request = PickRequest::new(false, 1);
    request.max_dimension = Some(DevicePixels(COVER_SIZE));
    request.quality = Some(percentage(0.8));
    match pick_images(request).await.into_iter().next() {
        Some(file) => about::set_cover(Some(file)).await,
        None => Ok(()),
    }
}

fn my_buttons() -> View {
    row()
        .child(tile(icons::PENCIL_SIMPLE, tr!("Sửa hồ sơ"), || nav::push(Route::Profile)))
        .child(tile(icons::QR_CODE_FILL, tr!("Mã QR"), || nav::push(Route::MyCode)))
}

/// What can be done with somebody else, which follows how the user knows them.
fn buttons(user: String, name: Memo<String>, error: Problem) -> impl IntoElement {
    let busy = signal(false);
    // The buttons change with the relation, before the work that changes it ends.
    let page = Owner::current();
    let relation = {
        let user = user.clone();
        computed(move || people::relation(&user))
    };
    dynamic(move || {
        let change = |icon: &'static str, label: &'static str, change: Change| {
            let (page, user) = (page, user.clone());
            tile(icon, label, move || {
                let user = user.clone();
                page.run(|| ui::attempt(busy, error, async move { people::change(&user, change).await }));
            })
        };
        let call = |icon: &'static str, label: &'static str, video: bool| {
            let user = user.clone();
            tile(icon, label, move || {
                let user = user.clone();
                ui::attempt(busy, error, async move {
                    let chat = chat_with(&user).await?;
                    call::start(&chat, &name.get_untracked(), Some(user), video);
                    Ok(())
                });
            })
        };
        // To a stranger too, who may refuse it.
        let write = || {
            let user = user.clone();
            tile(icons::CHAT_CIRCLE_FILL, tr!("Nhắn tin"), move || {
                let user = user.clone();
                ui::attempt(busy, error, async move {
                    nav::open_room(&chat_with(&user).await?);
                    Ok(())
                });
            })
        };
        let known = relation.get();
        let row = match known {
            Some(Relation::Friend) => row()
                .child(write())
                .child(call(icons::PHONE_FILL, tr!("Gọi"), false))
                .child(call(icons::VIDEO_CAMERA_FILL, tr!("Gọi video"), true)),
            Some(Relation::Incoming) => row()
                .child(change(icons::USER_PLUS_FILL, tr!("Đồng ý"), Change::Add))
                .child(change(icons::X, tr!("Từ chối"), Change::Remove))
                .child(write()),
            Some(Relation::Outgoing) => row().child(change(icons::X, tr!("Hủy lời mời"), Change::Remove)).child(write()),
            Some(Relation::Blocked) => row().child(change(icons::CHECK, tr!("Bỏ chặn"), Change::Unblock)),
            None => row().child(change(icons::USER_PLUS_FILL, tr!("Kết bạn"), Change::Add)).child(write()),
        };
        let (page, user) = (page, user.clone());
        row.child(tile(icons::DOTS_THREE, tr!("Thêm"), move || {
            let user = user.clone();
            page.run(|| ui::attempt(busy, error, async move { more(&user, known).await }));
        }))
        .into_element()
    })
}

/// The conversation with somebody, made the first time.
pub(in crate::pages) async fn chat_with(user: &str) -> Result<String, ApiError> {
    if let Some(chat) = untracked(|| chat::with_person(user)) {
        return Ok(chat);
    }
    let chat = db::start_direct_chat(&session::token().await?, user).await?;
    chat::refresh_conversations().await?;
    Ok(chat)
}

/// What is done less often.
async fn more(user: &str, relation: Option<Relation>) -> Result<(), ApiError> {
    let friend = relation == Some(Relation::Friend);
    let mut sheet = alert_dialog().title(tr!("Thêm")).action_sheet();
    if friend {
        sheet = sheet.action("secret", language::either("Trò chuyện bí mật", "Secret chat"));
        sheet = sheet.action("chat", tr!("Biệt danh và thiết lập trò chuyện"));
    }
    sheet = sheet.action("report", tr!("Báo cáo"));
    if friend {
        sheet = sheet.destructive("remove", tr!("Xóa bạn"));
    }
    if relation != Some(Relation::Blocked) {
        sheet = sheet.destructive("block", tr!("Chặn"));
    }
    let answer = sheet.cancel("cancel", tr!("Hủy")).show().await.ok().and_then(|answer| answer.action);
    match answer.as_deref() {
        Some("chat") => nav::push(Route::Details(chat_with(user).await?)),
        Some("secret") => secret::open_with(user).await?,
        Some("report") => report::ask(user, None).await?,
        Some("remove") if ui::confirm(tr!("Xóa người này khỏi bạn bè?"), tr!("Xóa bạn")).await => {
            people::change(user, Change::Remove).await?;
        }
        Some("block") if ui::confirm(tr!("Chặn người này? Hai bạn sẽ không nhắn tin được."), tr!("Chặn")).await => {
            people::change(user, Change::Block).await?;
        }
        _ => {}
    }
    Ok(())
}

fn row() -> View {
    view().flex_row().gap_2()
}

/// An icon over its name, as wide as those beside it.
fn tile(source: &'static str, label: &'static str, on_press: impl Fn() + 'static) -> impl IntoElement {
    button()
        .on_press(on_press)
        .accessibility_label(label)
        .flex_1()
        .items_center()
        .gap_1()
        .py(px(10.0))
        .rounded(px(14.0))
        .bg(move || theme().muted)
        .active(|s| s.opacity(0.6))
        .child(ui::icon(source, 22.0).text_color(move || theme().primary))
        .child(
            text(label)
                .number_of_lines(1)
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || theme().primary),
        )
}

/// What they say of themselves, and what they are called.
pub(super) fn facts(user: String) -> impl IntoElement {
    let mine = user == session::user_id();
    let read = move |what: fn(db::About) -> String| {
        let user = user.clone();
        computed(move || about::of(&user).map(what).unwrap_or_default())
    };
    let (bio, username, theirs) = (read(|a| a.bio), read(|a| a.username), read(|a| a.display_name));
    let id = read(|a| a.id);
    let renamed = move || people::nickname(&id.get()).is_some();
    let copied = signal(false);
    when(
        move || username.with(|name| !name.is_empty()),
        move || {
            ui::card()
                .py_1()
                .child(when(
                    move || bio.with(|bio| !bio.is_empty()),
                    move || fact(icons::INFO, move || bio.get(), || tr!("Giới thiệu")),
                ))
                .child(when(
                    move || mine && bio.with(String::is_empty),
                    || {
                        fact(icons::INFO, || tr!("Thêm giới thiệu").to_owned(), || tr!("Vài dòng về bạn, ai cũng xem được"))
                            .label(tr!("Thêm giới thiệu"))
                            .on_press(|| nav::push(Route::Profile))
                    },
                ))
                .child(when(renamed, move || {
                    fact(icons::USER_CIRCLE, move || theirs.get(), || tr!("Tên trên Wave"))
                }))
                .child(
                    fact(
                        icons::USER_CIRCLE,
                        move || format!("@{}", username.get()),
                        move || if copied.get() { tr!("Đã sao chép") } else { tr!("Tên người dùng") },
                    )
                    .label(move || SharedString::from(tr!("Sao chép @{0}", username.get())))
                    .on_press(move || {
                        drop(set_clipboard_text(format!("@{}", username.get_untracked())));
                        copied.set(true);
                    }),
                )
        },
    )
}

fn fact(
    source: &'static str,
    words: impl Fn() -> String + 'static,
    what: impl Fn() -> &'static str + 'static,
) -> View {
    view()
        .flex_row()
        .items_center()
        .gap(px(14.0))
        .px_4()
        .py(px(10.0))
        .child(ui::icon(source, 22.0).text_color(move || theme().muted_foreground))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .child(text(words).text_size(px(16.0)).text_color(move || theme().card_foreground))
                .child(ui::hint(what)),
        )
}
