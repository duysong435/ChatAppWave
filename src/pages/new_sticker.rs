//! Making a sticker of a picture: which part of it, in what shape.

use std::sync::Arc;

use image::RgbaImage;
use nsh_base::{SliderValue, slider, theme};
use nsh_core::{
    element::{ImageSrc, NavPage, ResponderEvent, TouchClaim},
    geometry::DevicePixels,
    picker::PickRequest,
    prelude::*,
};

use crate::{
    icons, nav,
    stickers::{
        make::{self, Cut, MAX_ZOOM, Shape},
        own,
    },
    supabase::ApiError,
    ui,
};

/// The longer side of a picture taken: sharp, also when a part is enlarged.
const PICTURE_SIZE: u32 = 1280;
/// The side of the sticker on this page, in points.
const SHOWN: f32 = 240.0;

/// A picture to cut from, and a small one that shows at once what a change does.
#[derive(Clone)]
struct Picture {
    whole: Arc<RgbaImage>,
    small: Arc<RgbaImage>,
}

pub(crate) fn new_sticker() -> NavPage {
    let picture = signal(None::<Picture>);
    let cut = signal(Cut::default());
    let busy = signal(false);
    let error = signal(None::<&'static str>);
    let choose = move || {
        error.set(None);
        spawn(async move {
            match pick().await {
                Some(Some(chosen)) => {
                    if picture.try_set(Some(chosen)) {
                        cut.update(|cut| *cut = Cut { shape: cut.shape, edge: cut.edge, ..Cut::default() });
                    }
                }
                Some(None) => {
                    let _ = error.try_set(Some(tr!("Không đọc được ảnh này. Chọn ảnh khác.")));
                }
                None => {}
            }
        });
    };
    // There is nothing else to begin with.
    choose();
    let has_picture = move || picture.with(Option::is_some);
    let add = move || {
        let Some(Picture { whole, .. }) = picture.get_untracked() else {
            return;
        };
        let cut = cut.get_untracked();
        ui::attempt(busy, error, async move {
            let made = make::away(move || make::png(&make::cut(&whole, &cut, make::SIZE))).await.flatten();
            own::add(made.ok_or(ApiError::Unexpected)?).await?;
            nav::pop();
            Ok(())
        });
    };
    ui::titled_page(tr!("Tạo sticker")).child(ui::scroll_body(
        view()
            .child(
                view()
                    .items_center()
                    .py_2()
                    .child(when(has_picture, move || stage(picture, cut)).otherwise(move || empty(choose))),
            )
            .child(ui::error_line(error))
            .child(when(has_picture, move || {
                view()
                    .gap_3()
                    .child(view().items_center().child(ui::text_button(tr!("Chọn ảnh khác"), choose)))
                    .child(ui::section(tr!("Hình cắt")))
                    .child(
                        view()
                            .flex_row()
                            .flex_wrap()
                            .gap_2()
                            .child(shape(tr!("Vuông"), Shape::Square, cut))
                            .child(shape(tr!("Tròn"), Shape::Circle, cut))
                            .child(shape(tr!("Trái tim"), Shape::Heart, cut))
                            .child(shape(tr!("Cả ảnh"), Shape::Whole, cut)),
                    )
                    .child(
                        when(move || cut.get().shape == Shape::Whole, || {
                            ui::hint(tr!("Giữ nguyên cả ảnh. Ảnh PNG đã xóa nền thì viền ôm theo hình."))
                        })
                        .otherwise(move || zoom(picture, cut)),
                    )
                    .child(ui::switch_row(
                        tr!("Viền trắng"),
                        move || cut.get().edge,
                        move |edge| cut.update(|cut| cut.edge = edge),
                    ))
                    .child(ui::primary_button(tr!("Thêm vào sticker của tôi"), move || !busy.get(), add))
            })),
    ))
}

/// `None`: the user chose nothing; `Some(None)`: it is no picture the app reads.
async fn pick() -> Option<Option<Picture>> {
    let mut request = PickRequest::new(false, 1);
    request.max_dimension = Some(DevicePixels(PICTURE_SIZE.cast_signed()));
    // Asked for so that a photo comes upright.
    request.quality = Some(percentage(0.92));
    let file = pick_images(request).await.into_iter().next()?;
    let read = make::away(move || {
        let whole = make::read(file.data.bytes(), PICTURE_SIZE)?;
        let small = make::smaller(&whole, make::PREVIEW * 2);
        Some(Picture { whole: Arc::new(whole), small: Arc::new(small) })
    });
    Some(read.await.flatten())
}

fn empty(choose: impl Fn() + 'static) -> impl IntoElement {
    nsh_base::button()
        .on_press(choose)
        .accessibility_label(tr!("Chọn ảnh"))
        .size(px(SHOWN))
        .rounded(px(32.0))
        .items_center()
        .justify_center()
        .gap_2()
        .bg(move || theme().accent)
        .active(|s| s.opacity(0.6))
        .child(ui::icon(icons::IMAGE, 40.0).text_color(move || theme().primary))
        .child(ui::hint(tr!("Chọn ảnh")))
}

impl PartialEq for Picture {
    /// The same one, without a look at its pixels.
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.whole, &other.whole)
    }
}

/// The sticker as it will be. Dragging it moves the picture in its shape.
fn stage(picture: Signal<Option<Picture>>, cut: Signal<Cut>) -> impl IntoElement {
    let begun = signal(Cut::default());
    let shown = move || {
        let side = make::PREVIEW;
        let made = picture.with(|picture| picture.as_ref().map(|picture| make::cut(&picture.small, &cut.get(), side)));
        ImageSrc::rgba(side, side, made.unwrap_or_else(|| RgbaImage::new(side, side)).into_raw())
    };
    view()
        .size(px(SHOWN))
        .rounded(px(32.0))
        .bg(move || theme().accent)
        .label(tr!("Xem trước sticker"))
        .claim_touches(TouchClaim::on_start())
        .on_responder_grant(move |_: &ResponderEvent| begun.set(cut.get_untracked()))
        .on_responder_move(move |touch: &ResponderEvent| {
            let by = (touch.gesture.delta.x.0 / SHOWN, touch.gesture.delta.y.0 / SHOWN);
            let from = begun.get_untracked();
            change(picture, cut, |now, of| Cut { middle: from.middle, ..now }.moved(of, now.zoom, by));
        })
        .child(image(shown).size(px(SHOWN)))
}

fn change(picture: Signal<Option<Picture>>, cut: Signal<Cut>, to: impl FnOnce(Cut, (u32, u32)) -> Cut) {
    if let Some(of) = picture.with_untracked(|picture| picture.as_ref().map(|picture| picture.whole.dimensions())) {
        cut.set(to(cut.get_untracked(), of));
    }
}

fn shape(label: &'static str, shape: Shape, cut: Signal<Cut>) -> impl IntoElement {
    ui::chip(label, move || cut.get().shape == shape, move || cut.update(|cut| cut.shape = shape))
}

fn zoom(picture: Signal<Option<Picture>>, cut: Signal<Cut>) -> impl IntoElement {
    let percent = move || f64::from((cut.get().zoom - 1.0) / (MAX_ZOOM - 1.0) * 100.0);
    #[allow(clippy::cast_possible_truncation)]
    let closer = move |percent: f64| {
        let zoom = 1.0 + percent as f32 / 100.0 * (MAX_ZOOM - 1.0);
        change(picture, cut, |cut, of| cut.moved(of, zoom, (0.0, 0.0)));
    };
    view()
        .child(ui::hint(tr!("Kéo ảnh để chọn phần muốn giữ, kéo thanh dưới để phóng to.")))
        // Its start is off the edge of the screen: there Android takes a drag
        // for its own way back.
        .child(view().px(px(20.0)).child(
            slider()
                .accessibility_label(tr!("Phóng to"))
                .value(move || Some(SliderValue::Single(percent())))
                .on_change(move |value: &SliderValue| closer(value.end()))
                .track_style(|s| s.h(px(44.0)).px(px(12.0)).justify_center())
                .indicator_style(move |s| s.h(px(4.0)).rounded(px(2.0)).bg(theme().muted_foreground.opacity(0.3)))
                .range_style(move |s| s.rounded(px(2.0)).bg(theme().primary))
                .thumb_style(move |s| s.size(px(24.0)).rounded(px(12.0)).bg(theme().primary)),
        ))
}
