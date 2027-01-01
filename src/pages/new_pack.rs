//! Sharing a pack in the store: the user's own stickers, and pictures of the
//! phone, which become stickers of theirs first.

use std::collections::HashMap;

use nsh_base::{button, theme};
use nsh_core::{element::NavPage, geometry::DevicePixels, picker::PickRequest, prelude::*};

use crate::{
    icons, media,
    nav::{self, Route},
    session,
    stickers::{
        Pack, Sticker,
        make::{self, Cut, Shape},
        own, pictures, shelf,
    },
    supabase::{
        ApiError,
        stickers::{self, Which},
        storage::{self, Bucket},
    },
    ui,
};

/// As the server has it.
const FEWEST: usize = 3;
const MOST: usize = 30;
const LONGEST_TITLE: u32 = 40;
/// The longer side of a picture taken: a sticker is smaller.
const PICTURE_SIZE: u32 = 900;
const TILE: f32 = 72.0;

pub(crate) fn new_pack() -> NavPage {
    let title = signal(String::new());
    // Own stickers, in the order they were chosen.
    let chosen = signal(Vec::<String>::new());
    let busy = signal(false);
    let error = signal(None::<&'static str>);
    // What takes a while says how far it is.
    let doing = signal(None::<String>);
    // The same for each try: what was uploaded is not uploaded again.
    let pack = uuid::Uuid::new_v4().to_string();
    let names = signal(HashMap::<String, String>::new());

    ui::attempt(busy, error, own::refresh());

    let take = move || {
        ui::attempt(busy, error, async move {
            let taken = take_pictures(chosen, doing).await;
            let _ = doing.try_set(None);
            taken
        });
    };
    let share = move || {
        let id = pack.clone();
        ui::attempt(busy, error, async move {
            let title = title.with_untracked(|title| title.split_whitespace().collect::<Vec<_>>().join(" "));
            let shared = upload(&id, &title, &chosen.get_untracked(), names, doing).await;
            let _ = doing.try_set(None);
            let pack = shared?;
            super::sticker_store::changed();
            nav::pop();
            nav::push(Route::StickerPack(pack));
            Ok(())
        });
    };
    let count = move || chosen.with(Vec::len);
    let ready = move || {
        !busy.get() && (FEWEST..=MOST).contains(&count()) && title.with(|title| !title.trim().is_empty())
    };

    ui::titled_page(tr!("Đăng bộ sticker")).child(ui::grouped_body(
        view()
            .child(ui::field(tr!("Tên bộ sticker"), title).max_length(LONGEST_TITLE))
            .child(ui::hint(
                tr!("Mọi người dùng Wave thấy bộ này và tên của bạn. Chỉ đăng hình bạn có quyền dùng; bộ bị nhiều người báo cáo sẽ bị ẩn."),
            ))
            .child(ui::section(move || tr!("Đã chọn {0} ({FEWEST}-{MOST})", count(), FEWEST, MOST)))
            .child(
                ui::card().flex_row().flex_wrap().justify_center().py_3().child(add_tile(take)).child(each(
                    move || own::all().unwrap_or_default(),
                    |id: &String| id.clone(),
                    move |id, _| tile(id.get_untracked(), chosen),
                )),
            )
            .child(ui::hint(tr!("Chạm sticker để chọn. Thêm ảnh thì ảnh cũng vào sticker của bạn. Muốn cắt hình thì tạo sticker trước.")))
            .child(ui::error_line(error))
            .child(when(
                move || doing.with(Option::is_some),
                move || ui::hint(move || doing.get().unwrap_or_default()),
            ))
            .child(ui::primary_button(tr!("Đăng lên kho"), ready, share)),
    ))
}

fn add_tile(take: impl Fn() + 'static) -> impl IntoElement {
    button().accessibility_label(tr!("Thêm ảnh")).on_press(take).p(px(6.0)).active(|s| s.opacity(0.5)).child(
        view()
            .size(px(TILE))
            .rounded(px(20.0))
            .items_center()
            .justify_center()
            .bg(move || theme().accent)
            .child(ui::icon(icons::PLUS, 28.0).text_color(move || theme().primary)),
    )
}

/// One of the user's stickers, with its place in the pack once it is chosen.
fn tile(id: String, chosen: Signal<Vec<String>>) -> impl IntoElement {
    let picture = own::picture(&id);
    media::want(&picture);
    let path = computed(move || if let media::File::Here(path) = media::file(&picture) { Some(path) } else { None });
    let of = id.clone();
    let place = computed(move || chosen.with(|chosen| chosen.iter().position(|other| *other == of)));
    button()
        .accessibility_label(move || {
            Some(match place.get() {
                Some(place) => tr!("Sticker, đã chọn thứ {0}", place + 1).into(),
                None => tr!("Sticker, chưa chọn").into(),
            })
        })
        .on_press(move || {
            chosen.update(|chosen| match chosen.iter().position(|other| *other == id) {
                Some(place) => drop(chosen.remove(place)),
                None if chosen.len() < MOST => chosen.push(id.clone()),
                None => {}
            });
        })
        .p(px(6.0))
        .active(|s| s.opacity(0.5))
        .child(
            view()
                .size(px(TILE))
                .rounded(px(20.0))
                .bg(move || {
                    if place.get().is_some() || path.with(Option::is_none) { theme().accent } else { AdaptiveColor::TRANSPARENT }
                })
                .child(when(
                    move || path.with(Option::is_some),
                    move || image(move || path.get().unwrap_or_default()).size(px(TILE)),
                ))
                .child(when(
                    move || place.get().is_some(),
                    move || {
                        view()
                            .absolute()
                            .top(px(0.0))
                            .right(px(0.0))
                            .size(px(24.0))
                            .rounded(px(12.0))
                            .items_center()
                            .justify_center()
                            .bg(move || theme().primary)
                            .child(
                                text(move || place.get().map(|place| (place + 1).to_string()).unwrap_or_default())
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(move || theme().primary_foreground),
                            )
                    },
                )),
        )
}

/// Makes stickers of pictures the user picks, all of each, and chooses them.
async fn take_pictures(chosen: Signal<Vec<String>>, doing: Signal<Option<String>>) -> Result<(), ApiError> {
    let room = MOST - chosen.with_untracked(Vec::len).min(MOST);
    if room == 0 {
        return Ok(());
    }
    #[allow(clippy::cast_possible_truncation)]
    let mut request = PickRequest::new(true, room as u32);
    request.max_dimension = Some(DevicePixels(PICTURE_SIZE.cast_signed()));
    // Asked for so that a photo comes upright.
    request.quality = Some(percentage(0.92));
    let files = pick_images(request).await;
    let all = files.len();
    let mut unread = false;
    for (at, file) in files.into_iter().enumerate() {
        let _ = doing.try_set(Some(tr!("Đang thêm ảnh {0}/{all}…", at + 1, all)));
        let made = make::away(move || {
            let whole = make::read(file.data.bytes(), PICTURE_SIZE)?;
            make::png(&make::cut(&whole, &Cut { shape: Shape::Whole, ..Cut::default() }, make::SIZE))
        });
        let Some(png) = made.await.flatten() else {
            unread = true;
            continue;
        };
        let id = own::add(png).await?;
        // The page may have closed meanwhile; the sticker stays the user's.
        let Some(mut now) = chosen.try_get() else {
            return Ok(());
        };
        now.push(id);
        chosen.set(now);
    }
    if unread { Err(ApiError::Refused { status: 415, code: "InvalidMimeType".to_owned() }) } else { Ok(()) }
}

/// Uploads copies of the chosen stickers, and puts them in the store.
async fn upload(
    id: &str,
    title: &str,
    chosen: &[String],
    names: Signal<HashMap<String, String>>,
    doing: Signal<Option<String>>,
) -> Result<Pack, ApiError> {
    let mut shared = Vec::new();
    let mut known = names.get_untracked();
    for (at, own) in chosen.iter().enumerate() {
        let _ = doing.try_set(Some(tr!("Đang đăng {0}/{1}…", at + 1, chosen.len())));
        let name = if let Some(name) = known.get(own) {
            name.clone()
        } else {
            let name = uuid::Uuid::new_v4().to_string();
            let bytes = own::bytes(own).await?;
            // Only shows faster with it on the device.
            pictures::keep(&name, &bytes);
            storage::upload(&session::token().await?, Bucket::Stickers, &name, "image/png", bytes).await?;
            known.insert(own.clone(), name.clone());
            let _ = names.try_set(known.clone());
            name
        };
        shared.push(name);
    }
    let token = session::token().await?;
    stickers::share(&token, id, title, &shared).await?;
    // It is there now, whatever comes of this.
    if let Err(problem) = shelf::refresh().await {
        log::warn!("the shared pack is not at hand yet: {problem:?}");
    }
    let known = stickers::packs(&token, Which::Mine, "", 0).await.unwrap_or_default();
    Ok(known.into_iter().find(|pack| pack.id == id).unwrap_or_else(|| Pack {
        id: id.to_owned(),
        title: title.to_owned(),
        stickers: shared.into_iter().map(Sticker::of_a_user).collect(),
        author_id: Some(session::user_id()),
        ..Pack::default()
    }))
}
