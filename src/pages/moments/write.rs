//! Making a moment: words on a color, or a picture with words.

use std::{cell::Cell, fs, rc::Rc};

use nsh_base::button;
use nsh_core::{
    element::NavPage,
    geometry::DevicePixels,
    picker::{PickRequest, PickedStatus},
    prelude::*,
};

use super::{big_words, colored};
use crate::{
    look::LOOKS,
    media::{self, File},
    moments, nav, session,
    supabase::posts::Picture,
    ui,
};

const MAX_LENGTH: u32 = 500;
/// The longer side of a picture.
const PICTURE_SIZE: i32 = 1600;

pub(crate) fn write_moment() -> NavPage {
    let words = signal(String::new());
    let color = signal(1_usize);
    let picture = signal(None::<Picture>);
    let (busy, error) = (signal(false), signal(None::<&'static str>));
    // The same when the user tries again, so that nothing is there twice.
    let id = uuid::Uuid::new_v4().to_string();
    let published = Rc::new(Cell::new(false));
    // The picture of one that is not published goes with the page, which may go
    // with the whole app, when nothing can be asked of it any more: hence a path.
    if let Some(path) = media::place(&id) {
        let published = published.clone();
        cleanup(move || {
            if !published.get() {
                let _ = fs::remove_file(path);
            }
        });
    }
    let ready = move || !busy.get() && (picture.with(Option::is_some) || words.with(|words| !words.trim().is_empty()));
    let submit = {
        let id = id.clone();
        move || {
            dismiss_keyboard();
            let (id, published) = (id.clone(), published.clone());
            ui::attempt(busy, error, async move {
                let picture = picture.get_untracked();
                moments::publish(&id, &words.get_untracked(), picture.as_ref(), color.get_untracked()).await?;
                published.set(true);
                nav::pop();
                Ok(())
            });
        }
    };
    let choose = {
        let id = id.clone();
        move || {
            let id = id.clone();
            spawn(async move {
                match pick(&id).await {
                    Ok(Some(chosen)) => drop(picture.try_set(Some(chosen))),
                    Ok(None) => {}
                    Err(problem) => drop(error.try_set(Some(problem))),
                }
            });
        }
    };
    let shown = move || {
        let said = words.get();
        if said.trim().is_empty() { tr!("Bạn đang nghĩ gì?").to_owned() } else { said }
    };
    let colors = (0..LOOKS.len()).map(move |at| {
        button()
            .accessibility_label(move || {
                let chosen = if color.get() == at { tr!(", đang chọn") } else { "" };
                Some(SharedString::from(tr!("Màu {0}{chosen}", LOOKS[at].label, chosen)))
            })
            .on_press(move || color.set(at))
            .p(px(3.0))
            .rounded(px(22.0))
            .border_2()
            .border_color(move || {
                if color.get() == at { nsh_base::theme().primary } else { AdaptiveColor::TRANSPARENT }
            })
            .child(colored(at).size(px(34.0)).rounded(px(17.0)))
    });
    ui::titled_page(tr!("Khoảnh khắc mới")).child(ui::scroll_body(
        view()
            .child(dynamic(move || match picture.get() {
                Some(picture) => preview(&picture).into_element(),
                None => colored(color.get())
                    .h(px(260.0))
                    .rounded(px(20.0))
                    .items_center()
                    .justify_center()
                    .p_4()
                    .overflow_hidden()
                    .child(big_words(shown))
                    .into_element(),
            }))
            .child(when(
                move || picture.with(Option::is_none),
                move || view().flex_row().flex_wrap().gap_1().children(colors.clone()),
            ))
            .child(ui::field(tr!("Viết gì đó…"), words).multiline(true).max_length(MAX_LENGTH).max_h(px(160.0)))
            .child(
                view()
                    .flex_row()
                    .gap_3()
                    .child(ui::text_button(
                        move || if picture.with(Option::is_some) { tr!("Đổi ảnh") } else { tr!("Chọn ảnh") },
                        choose,
                    ))
                    .child(when(
                        move || picture.with(Option::is_some) && !busy.get(),
                        move || ui::text_button(tr!("Bỏ ảnh"), move || picture.set(None)),
                    )),
            )
            .child(ui::hint(tr!("Bạn bè của bạn thấy trong 24 giờ, và bạn biết ai đã xem.")))
            .child(ui::error_line(error))
            .child(ui::primary_button(
                move || if busy.get() { tr!("Đang đăng…") } else { tr!("Đăng") },
                ready,
                submit,
            )),
    ))
}

/// `None`: the user chose nothing.
async fn pick(id: &str) -> Result<Option<Picture>, &'static str> {
    let mut request = PickRequest::new(false, 1);
    request.max_dimension = Some(DevicePixels(PICTURE_SIZE));
    request.quality = Some(percentage(0.8));
    let Some(file) = pick_images(request).await.into_iter().next() else {
        return Ok(None);
    };
    let bytes = file.data.bytes();
    let fits = !bytes.is_empty() && bytes.len() as u64 <= media::MAX_BYTES;
    if file.status != PickedStatus::Read || !fits || !media::keep(id, bytes) {
        return Err(tr!("Ảnh không dùng được: rỗng, hoặc lớn hơn 25 MB."));
    }
    let side = |side: DevicePixels| u32::try_from(side.0).unwrap_or(1).clamp(1, 20_000);
    Ok(Some(Picture { id: id.to_owned(), width: side(file.size.width), height: side(file.size.height) }))
}

fn preview(picture: &Picture) -> impl IntoElement + use<> {
    let file = picture.file(&session::user_id());
    let path = computed(move || match media::file(&file) {
        File::Here(path) => path,
        _ => String::new(),
    });
    view().h(px(320.0)).rounded(px(20.0)).overflow_hidden().bg(rgb(0x0000_0000)).child(
        image(move || path.get()).flex_1().object_fit(ResizeMode::Contain).label(tr!("Ảnh đã chọn")),
    )
}
