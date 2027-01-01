//! Writing a post, or changing one.

use std::{cell::RefCell, fs, path::PathBuf, rc::Rc};

use nsh_base::{button, theme};
use nsh_core::{
    element::NavPage,
    geometry::DevicePixels,
    picker::{PickRequest, PickedStatus},
    prelude::*,
};

use crate::{
    icons, media, nav::{self, Origin}, posts, session,
    language,
    supabase::posts::{Audience, Picture},
    ui,
};

const MAX_LENGTH: u32 = 5000;
const MAX_PICTURES: usize = 10;
/// The longer side of a picture.
const PICTURE_SIZE: i32 = 1600;

/// The files of pictures chosen for a post that is not posted yet: they are
/// removed from the device with the page.
#[derive(Clone, Default)]
struct Chosen(Rc<RefCell<Vec<PathBuf>>>);

/// Held by the page. It may go with the whole app, when nothing can be asked of
/// it any more: hence paths.
struct Page(Chosen);

impl Drop for Page {
    fn drop(&mut self) {
        for path in self.0.0.take() {
            let _ = fs::remove_file(path);
        }
    }
}

/// `editing`: the user's post to change; its pictures stay as they are.
pub(crate) fn write_post(editing: Option<String>) -> NavPage {
    let old = editing.as_ref().and_then(|id| untracked(|| posts::post(id)));
    let title = if editing.is_some() { tr!("Sửa bài đăng") } else { tr!("Đăng bài") };
    let page = ui::titled_page(title);
    if editing.is_some() && old.is_none() {
        return page;
    }
    let words = signal(old.as_ref().map(|old| old.body.clone()).unwrap_or_default());
    let friends = signal(old.as_ref().is_none_or(|old| old.audience == Audience::Friends));
    let pictures = signal(Vec::<Picture>::new());
    let busy = signal(false);
    let error = signal(None::<&'static str>);
    let chosen = Chosen::default();
    let held = Page(chosen.clone());
    spawn(async move {
        // For as long as the page is there.
        let _held = held;
        std::future::pending::<()>().await;
    });

    let has_pictures = old.as_ref().is_some_and(|old| !old.pictures.is_empty());
    let ready = move || {
        !busy.get() && (has_pictures || words.with(|words| !words.trim().is_empty()) || pictures.with(|p| !p.is_empty()))
    };
    // The same when the user tries again, so that nothing is posted twice.
    let id = uuid::Uuid::new_v4().to_string();
    let submit = {
        let (editing, chosen) = (editing.clone(), chosen.clone());
        move || {
            dismiss_keyboard();
            let (id, editing, chosen) = (id.clone(), editing.clone(), chosen.clone());
            let audience = if friends.get_untracked() { Audience::Friends } else { Audience::Me };
            ui::attempt(busy, error, async move {
                let body = words.get_untracked();
                match editing {
                    Some(old) => posts::edit(&old, &body, audience).await?,
                    None => {
                        posts::publish(&id, &body, &pictures.get_untracked(), audience).await?;
                        chosen.0.take();
                    }
                }
                nav::pop();
                Ok(())
            });
        }
    };
    let is_new = editing.is_none();
    let here = Owner::current();
    page.child(ui::scroll_body(
        view()
            .child(
                ui::field(tr!("Bạn đang nghĩ gì?"), words)
                    .multiline(true)
                    .max_length(MAX_LENGTH)
                    .min_h(px(120.0))
                    .max_h(px(300.0)),
            )
            .child(is_new.then(|| {
                view().gap_2().child(previews(pictures, busy)).child(when(
                    move || pictures.with(|p| p.len() < MAX_PICTURES) && !busy.get(),
                    move || {
                        let chosen = chosen.clone();
                        view().items_start().child(ui::text_button(tr!("Thêm ảnh"), move || {
                            // The button goes once there are enough.
                            here.run(|| spawn(add(pictures, chosen.clone(), error)));
                        }))
                    },
                ))
            }))
            .child(has_pictures.then(|| ui::hint(tr!("Ảnh của bài giữ nguyên."))))
            .child(ui::switch_row(tr!("Bạn bè xem được"), move || friends.get(), move |on| friends.set(on)))
            .child(ui::hint(move || {
                if friends.get() {
                    tr!("Mọi bạn bè của bạn thấy, thích và bình luận được bài này.")
                } else {
                    tr!("Chỉ bạn thấy bài này.")
                }
            }))
            .child(ui::error_line(error))
            .child(ui::primary_button(
                move || match (busy.get(), is_new) {
                    (true, true) => tr!("Đang đăng…"),
                    (true, _) => tr!("Đang lưu…"),
                    (_, true) => tr!("Đăng"),
                    _ => tr!("Lưu"),
                },
                ready,
                submit,
            )),
    ))
}

async fn add(pictures: Signal<Vec<Picture>>, chosen: Chosen, error: Signal<Option<&'static str>>) {
    let room = MAX_PICTURES.saturating_sub(pictures.with_untracked(Vec::len));
    let mut request = PickRequest::new(true, u32::try_from(room).unwrap_or(1));
    request.max_dimension = Some(DevicePixels(PICTURE_SIZE));
    request.quality = Some(percentage(0.8));
    let mut all = true;
    for file in pick_images(request).await.into_iter().take(room) {
        let id = uuid::Uuid::new_v4().to_string();
        let bytes = file.data.bytes();
        let fits = !bytes.is_empty() && bytes.len() as u64 <= media::MAX_BYTES;
        if file.status != PickedStatus::Read || !fits || !media::keep(&id, bytes) {
            all = false;
            continue;
        }
        chosen.0.borrow_mut().extend(media::place(&id));
        let side = |side: DevicePixels| u32::try_from(side.0).unwrap_or(1).clamp(1, 20_000);
        let picture = Picture { id, width: side(file.size.width), height: side(file.size.height) };
        pictures.update(|pictures| pictures.push(picture));
    }
    if !all {
        let _ = error.try_set(Some(tr!("Có ảnh không dùng được: rỗng, hoặc lớn hơn 25 MB.")));
    }
}

/// How high a chosen picture shows.
const PREVIEW: f32 = 180.0;

fn previews(pictures: Signal<Vec<Picture>>, busy: Signal<bool>) -> impl IntoElement {
    view().flex_row().flex_wrap().gap_2().child(each(
        move || pictures.get(),
        |picture: &Picture| picture.id.clone(),
        move |picture, _| {
            let picture = picture.get_untracked();
            let file = picture.file(&session::user_id());
            let from = Origin { conversation: None, user: session::user_id(), name: super::name_of(&session::user_id()), at: String::new() };
            // All of it shows, as it will in the post.
            view()
                .h(px(PREVIEW))
                .w(px((PREVIEW * super::ratio(&file)).clamp(64.0, 320.0)))
                .rounded(px(12.0))
                .overflow_hidden()
                .flex_row()
                .child(super::tile(file, from))
                .child(
                    button()
                        .on_press(move || {
                            media::forget(&picture.id);
                            pictures.update(|pictures| pictures.retain(|other| other.id != picture.id));
                        })
                        .disabled(move || busy.get())
                        .accessibility_label(language::either("Bỏ ảnh này", "Remove this photo"))
                        .absolute()
                        .right(px(0.0))
                        .top(px(0.0))
                        .size(px(40.0))
                        .items_center()
                        .justify_center()
                        .child(
                            view()
                                .size(px(26.0))
                                .rounded(px(13.0))
                                .items_center()
                                .justify_center()
                                .bg(move || theme().background)
                                .child(ui::icon(icons::X, 15.0).text_color(move || theme().foreground)),
                        ),
                )
        },
    ))
}
