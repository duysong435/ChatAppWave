//! What a bubble shows of a message's file, and what pressing it does.

use nsh_base::{alert_dialog, button, theme};
use nsh_core::{color::rgba, element::VideoProgress, platform::Lifecycle, prelude::*};

use super::{actions, counted, open_menu, words::STICKER};
use crate::{
    chat::{self, Delivery, Message},
    export, icons,
    look::Look,
    media::{self, File},
    nav::{self, Origin, Route},
    supabase::{
        ApiError,
        db::{Attachment, Kind},
    },
    ui::{self, ink},
};

/// The largest a picture is in a bubble.
const WIDTH: f64 = 220.0;
const HEIGHT: f64 = 300.0;

pub(super) fn content(
    attachment: Memo<Option<Attachment>>,
    mine: Memo<bool>,
    look: Memo<Look>,
) -> impl IntoElement {
    dynamic(move || match attachment.get() {
        None => view().into_element(),
        Some(attachment) => match attachment.kind {
            Kind::Image if attachment.is_sticker() => sticker(attachment).into_element(),
            Kind::Image => picture(attachment).into_element(),
            Kind::File if attachment.is_round() => round(attachment).into_element(),
            Kind::File if attachment.is_video() => video(attachment).into_element(),
            Kind::Voice => voice(&attachment, mine, look).into_element(),
            Kind::File => file(&attachment, mine, look).into_element(),
        },
    })
}

/// Shows the picture, plays the voice, opens the file.
pub(in crate::pages) fn press(attachment: &Attachment, from: &Origin, error: Signal<Option<&'static str>>) {
    if attachment.is_video() {
        nav::push(Route::Video(attachment.clone()));
        return;
    }
    if attachment.is_sticker() {
        // All of it shows already.
        media::want_again(attachment);
        return;
    }
    match (attachment.kind, untracked(|| media::file(attachment))) {
        (Kind::File, _) => {
            let attachment = attachment.clone();
            spawn(async move {
                let opened = if attachment.key.is_some() { take_out(&attachment).await } else { media::open(&attachment).await };
                if let Err(problem) = opened {
                    let _ = error.try_set(Some(problem.message()));
                }
            });
        }
        (_, File::Failed) => media::want(attachment),
        (Kind::Image, _) => nav::push(Route::Picture(attachment.clone(), from.clone())),
        (Kind::Voice, File::Here(path)) => media::toggle(attachment.message_id(), &path),
        (Kind::Voice, File::Loading) => {}
    }
}

/// Saves a file of a secret chat: no other app could open it where it is.
async fn take_out(file: &Attachment) -> Result<(), ApiError> {
    let question = tr!("Lưu {0} vào mục Tải xuống? Ở đó file không còn được mã hóa.", file.name);
    if !ui::confirm(&question, tr!("Lưu")).await {
        return Ok(());
    }
    let (title, told) = if export::file(&file.name, media::bytes(file).await?).await {
        (tr!("Đã lưu vào Tải xuống"), file.name.clone())
    } else {
        (tr!("Máy này không lưu được"), tr!("Cần Android 10 trở lên và còn chỗ trống.").to_owned())
    };
    let _ = alert_dialog().title(title).description(told).action("ok", tr!("Đóng")).show().await;
    Ok(())
}

/// The size of a picture in its bubble, in its own proportions.
fn fitted(width: Option<f64>, height: Option<f64>) -> (f64, f64) {
    match (width, height) {
        (Some(width), Some(height)) if width >= 1.0 && height >= 1.0 => {
            let scale = (WIDTH / width).min(HEIGHT / height);
            // Neither a line nor a dot, whatever the proportions.
            ((width * scale).max(48.0), (height * scale).max(48.0))
        }
        _ => (WIDTH, WIDTH),
    }
}

#[allow(clippy::cast_possible_truncation)]
fn picture(attachment: Attachment) -> impl IntoElement {
    let (width, height) = fitted(attachment.width, attachment.height);
    media::want(&attachment);
    let file = computed(move || media::file(&attachment));
    view()
        .w(px(width as f32))
        .h(px(height as f32))
        .rounded(px(20.0))
        .items_center()
        .justify_center()
        .bg(move || theme().accent)
        .label(tr!("Ảnh"))
        .child(
            when(
                move || file.with(|file| matches!(file, File::Here(_))),
                move || {
                    image(move || match file.get() {
                        File::Here(path) => path,
                        _ => String::new(),
                    })
                    .w(px(width as f32))
                    .h(px(height as f32))
                    .rounded(px(20.0))
                },
            )
            .otherwise(move || {
                ui::hint(move || match file.get() {
                    File::Failed => tr!("Không tải được. Chạm để thử lại."),
                    _ => tr!("Đang tải ảnh…"),
                })
            }),
        )
}

/// One that somebody made: nothing around it, as with the app's own.
fn sticker(attachment: Attachment) -> impl IntoElement {
    media::want(&attachment);
    let file = computed(move || media::file(&attachment));
    view()
        .size(px(STICKER))
        .items_center()
        .justify_center()
        .label("Sticker")
        .child(
            when(
                move || file.with(|file| matches!(file, File::Here(_))),
                move || {
                    image(move || match file.get() {
                        File::Here(path) => path,
                        _ => String::new(),
                    })
                    .size(px(STICKER))
                },
            )
            .otherwise(move || {
                ui::hint(move || match file.get() {
                    File::Failed => tr!("Không tải được. Chạm để thử lại."),
                    _ => tr!("Đang tải…"),
                })
            }),
        )
}

/// How wide an album is, and the room between its pictures.
const ALBUM: f32 = 240.0;
const GAP: f32 = 2.0;

/// How many pictures are in each line of an album: two or three, and one only
/// over two others.
fn lines(count: usize) -> Vec<usize> {
    let twos = match count % 3 {
        _ if count < 2 => return vec![1; count],
        _ if count == 3 => return vec![1, 2],
        0 => 0,
        1 => 2,
        _ => 1,
    };
    let mut lines = vec![2; twos];
    lines.resize(twos + (count - 2 * twos) / 3, 3);
    lines
}

/// Pictures sent together, each a message of its own.
pub(super) fn album(
    conversation: SharedString,
    pictures: Memo<Vec<String>>,
    menu: Signal<Option<actions::Menu>>,
    error: Signal<Option<&'static str>>,
) -> impl IntoElement {
    dynamic(move || {
        let pictures = pictures.get();
        let mut rest = pictures.as_slice();
        let mut rows = Vec::new();
        for count in lines(pictures.len()) {
            let (line, after) = rest.split_at(count);
            rest = after;
            #[allow(clippy::cast_precision_loss)]
            let width = (ALBUM - GAP * (count - 1) as f32) / count as f32;
            let height = if count == 1 { 150.0 } else { width };
            let tiles = line.iter().map(|id| tile(&conversation, id, (width, height), menu, error).into_element());
            rows.push(view().flex_row().gap(px(GAP)).children(tiles.collect::<Vec<_>>()).into_element());
        }
        view().gap(px(GAP)).rounded(px(20.0)).overflow_hidden().children(rows).into_element()
    })
}

fn tile(
    conversation: &SharedString,
    id: &str,
    (width, height): (f32, f32),
    menu: Signal<Option<actions::Menu>>,
    error: Signal<Option<&'static str>>,
) -> impl IntoElement {
    let (of, id) = (conversation.clone(), id.to_owned());
    let message = computed(move || chat::message(&of, &id));
    let attachment = computed(move || message.with(|m| m.as_ref().and_then(|m| m.attachment.clone())));
    effect(move || {
        attachment.with(|attachment| attachment.iter().for_each(media::want));
    });
    let file = computed(move || attachment.with(|a| a.as_ref().map_or(File::Loading, media::file)));
    let reactions =
        computed(move || message.with(|m| m.as_ref().map(|m| counted(&m.reactions)).unwrap_or_default()));
    // What there is to say over the picture.
    let state = computed(move || {
        let delivery = message.with(|m| m.as_ref().map(|m| m.delivery));
        match (delivery, file.with(|file| matches!(file, File::Failed))) {
            (Some(Delivery::Failed), _) => tr!("Gửi lại"),
            (Some(Delivery::Sending | Delivery::Waiting), _) => tr!("Đang gửi…"),
            (_, true) => tr!("Tải lại"),
            _ => "",
        }
    });
    let conversation = conversation.clone();
    let frame = element_ref();
    let white = rgb(0x00ff_ffff);
    view()
        .element_ref(&frame)
        .w(px(width))
        .h(px(height))
        .items_center()
        .justify_center()
        .bg(move || theme().accent)
        .label(tr!("Ảnh"))
        .on_press(move || match message.get_untracked() {
            Some(message) if message.delivery == Delivery::Failed => chat::retry(&conversation, &message.id),
            Some(message) => {
                let from = Origin::message(&conversation, &message.sender_id, &message.created_at);
                message.attachment.iter().for_each(|file| press(file, &from, error));
            }
            None => {}
        })
        .on_long_press(move || {
            if let Some(message) = message.get_untracked() {
                open_menu(message, frame, menu);
            }
        })
        .child(when(
            move || file.with(|file| matches!(file, File::Here(_))),
            move || {
                image(move || match file.get() {
                    File::Here(path) => path,
                    _ => String::new(),
                })
                .w(px(width))
                .h(px(height))
                .object_fit(ResizeMode::Cover)
            },
        ))
        .child(when(
            move || state.with(|state| !state.is_empty()),
            move || over(move || state.get().to_owned(), white).absolute().left(px(4.0)).top(px(4.0)),
        ))
        .child(when(
            move || reactions.with(|reactions| !reactions.is_empty()),
            move || over(move || reactions.get(), white).absolute().left(px(4.0)).bottom(px(4.0)),
        ))
}

/// Words that can be read on any picture.
fn over(words: impl Fn() -> String + 'static, ink: impl Into<AdaptiveColor>) -> View {
    view()
        .px(px(6.0))
        .py(px(2.0))
        .rounded(px(8.0))
        .bg(rgba(0x0000_0080))
        .child(text(words).text_xs().text_color(ink.into()))
}

/// The picture of a video, with what pressing it does.
#[allow(clippy::cast_possible_truncation)]
fn video(attachment: Attachment) -> impl IntoElement {
    let (width, height) = fitted(attachment.width, attachment.height);
    // Room for the words.
    let (width, height) = (px(width.max(120.0) as f32), px(height.max(90.0) as f32));
    media::want_seen(&attachment);
    let of = attachment.clone();
    let file = computed(move || media::file(&of));
    {
        let attachment = attachment.clone();
        effect(move || {
            if file.with(|file| matches!(file, File::Here(_))) {
                spawn(media::make_poster(attachment.clone()));
            }
        });
    }
    let of = attachment.clone();
    let poster = computed(move || media::poster(&of));
    let length = ui::clock(attachment.duration.unwrap_or(0.0));
    let about = move || match file.get() {
        File::Here(_) => length.clone(),
        File::Failed => tr!("Không tải được").to_owned(),
        File::Loading if media::asked(&attachment) => tr!("{length} · Đang tải…", length),
        File::Loading => format!("{length} · {}", bytes(attachment.size)),
    };
    let white = rgb(0x00ff_ffff);
    view()
        .w(width)
        .h(height)
        .rounded(px(20.0))
        .overflow_hidden()
        .items_center()
        .justify_center()
        .bg(rgb(0x001f_2937))
        .label("Video")
        .child(when(
            move || poster.with(Option::is_some),
            move || {
                image(move || poster.get().unwrap_or_default())
                    .absolute()
                    .inset_0()
                    .w(width)
                    .h(height)
                    .rounded(px(20.0))
                    .object_fit(ResizeMode::Cover)
            },
        ))
        .child(
            view()
                .size(px(48.0))
                .rounded(px(24.0))
                .items_center()
                .justify_center()
                .bg(rgba(0x0000_0080))
                .child(ui::icon(icons::PLAY_FILL, 24.0).text_color(white)),
        )
        .child(
            view()
                .absolute()
                .left(px(6.0))
                .top(px(6.0))
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(8.0))
                .bg(rgba(0x0000_0080))
                .child(text(about).text_xs().text_color(white)),
        )
}

/// How wide a round video is.
const CIRCLE: f32 = 200.0;

/// Plays a round video where it is, or pauses it.
pub(super) fn play_round(attachment: &Attachment) {
    media::want_again(attachment);
    media::want(attachment);
    media::round::toggle(attachment.message_id());
}

fn round(attachment: Attachment) -> impl IntoElement {
    let circle = px(CIRCLE);
    let id = SharedString::from(attachment.message_id().to_owned());
    media::want_seen(&attachment);
    let of = attachment.clone();
    let file = computed(move || media::file(&of));
    {
        let attachment = attachment.clone();
        effect(move || {
            if file.with(|file| matches!(file, File::Here(_))) {
                spawn(media::make_poster(attachment.clone()));
            }
        });
    }
    let of = attachment.clone();
    let poster = computed(move || media::poster(&of));
    let now = {
        let id = id.clone();
        computed(move || media::round::playing(&id))
    };
    {
        let id = id.clone();
        cleanup(move || media::round::stop(&id));
    }
    // It is there to be looked at.
    effect(move || {
        if lifecycle() != Lifecycle::Active && now.get_untracked() == Some(false) {
            media::round::pause();
        }
    });
    let (at, broken) = (signal(0.0_f64), signal(false));
    let shows = computed(move || now.get().is_some() && !broken.get() && file.with(|file| matches!(file, File::Here(_))));
    let length = ui::clock(attachment.duration.unwrap_or(0.0));
    let about = move || match file.get() {
        _ if broken.get() => tr!("Máy này không phát được").to_owned(),
        File::Here(_) if shows.get() => format!("{} / {length}", ui::clock(at.get())),
        File::Here(_) => length.clone(),
        File::Failed => tr!("Không tải được").to_owned(),
        File::Loading if media::asked(&attachment) => tr!("{length} · Đang tải…", length),
        File::Loading => format!("{length} · {}", bytes(attachment.size)),
    };
    let white = rgb(0x00ff_ffff);
    view()
        .size(circle)
        .rounded(circle / 2.0)
        .overflow_hidden()
        .items_center()
        .justify_center()
        .bg(rgb(0x001f_2937))
        .label(tr!("Video tròn"))
        .child(when(
            move || poster.with(Option::is_some),
            move || {
                image(move || poster.get().unwrap_or_default())
                    .absolute()
                    .inset_0()
                    .size(circle)
                    .object_fit(ResizeMode::Cover)
            },
        ))
        .child(when(
            move || shows.get(),
            move || {
                let File::Here(path) = file.get_untracked() else {
                    return view().into_element();
                };
                let ended = id.clone();
                at.set(0.0);
                nsh_core::prelude::video(path)
                    .paused(move || now.get() == Some(true))
                    .on_progress(move |played: &VideoProgress| at.set(f64::from(played.current_time)))
                    .on_end(move || media::round::stop(&ended))
                    .on_error(move |error: &str| {
                        log::warn!("a round video does not play: {error}");
                        broken.set(true);
                    })
                    .absolute()
                    .inset_0()
                    .size(circle)
                    // The bubble takes the presses.
                    .pointer_events(PointerEvents::None)
                    .into_element()
            },
        ))
        .child(when(
            move || now.get() != Some(false) || !shows.get(),
            move || {
                view()
                    .size(px(48.0))
                    .rounded(px(24.0))
                    .items_center()
                    .justify_center()
                    .bg(rgba(0x0000_0080))
                    .child(ui::icon(icons::PLAY_FILL, 24.0).text_color(white))
            },
        ))
        .child(over(about, white).absolute().bottom(px(12.0)))
}

fn line(label: impl IntoReactive<SharedString>, mine: Memo<bool>) -> Text {
    text(label).text_size(px(16.0)).text_color(ink(mine))
}

/// What a file is, or does when pressed, on a disc.
fn emblem(
    source: impl Fn() -> &'static str + 'static,
    mine: Memo<bool>,
    look: Memo<Look>,
) -> impl IntoElement {
    view()
        .size(px(40.0))
        .flex_shrink_0()
        .rounded(px(20.0))
        .items_center()
        .justify_center()
        .bg(move || if mine.get() { ui::on_wave().opacity(0.22) } else { look.get().soft() })
        .child(
            ui::changing_icon(source, 21.0)
                .text_color(move || if mine.get() { ui::on_wave() } else { look.get().strong() }),
        )
}

fn voice(attachment: &Attachment, mine: Memo<bool>, look: Memo<Look>) -> impl IntoElement {
    media::want(attachment);
    let id = attachment.message_id().to_owned();
    let length = ui::clock(attachment.duration.unwrap_or(0.0));
    let (of, at) = (attachment.clone(), id.clone());
    let sign = move || match (media::file(&of), media::played(&at)) {
        (File::Failed | File::Loading, _) => icons::MICROPHONE,
        (_, Some(now)) if now.playing => icons::PAUSE_FILL,
        _ => icons::PLAY_FILL,
    };
    let (attachment, playing) = (attachment.clone(), id.clone());
    let words = move || match (media::file(&attachment), media::played(&id)) {
        (File::Failed, _) => tr!("Không tải được. Chạm để thử lại.").to_owned(),
        (File::Loading, _) => tr!("{length} · Đang tải…", length),
        (_, None) => tr!("Tin thoại {length}", length),
        (_, Some(now)) => format!("{} / {length}", ui::clock(now.position.as_secs_f64())),
    };
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .child(emblem(sign, mine, look))
        .child(line(words, mine).flex_shrink(1.0))
        .child(when(move || media::played(&playing).is_some(), move || {
            let ink = ui::ink(mine);
            button()
                .on_press(media::next_speed)
                .accessibility_label(tr!("Tốc độ phát"))
                .h(px(30.0))
                .min_w(px(44.0))
                .items_center()
                .justify_center()
                .rounded(px(15.0))
                .border_1()
                .border_color(ink)
                .active(|s| s.opacity(0.6))
                .child(
                    text(|| format!("{}x", media::speed()).replace('.', ","))
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(ink),
                )
        }))
}

/// A picture that is seen once says so in place of it.
pub(super) fn once(message: Memo<Option<Message>>, mine: Memo<bool>, look: Memo<Look>) -> impl IntoElement {
    let opened = computed(move || message.with(|m| m.as_ref().is_some_and(|m| m.opened)));
    // Of one that was being looked at when the app was stopped.
    if opened.get_untracked()
        && let Some(file) = message.with_untracked(|m| m.as_ref().and_then(|m| m.attachment.clone()))
        && !untracked(|| media::asked(&file))
    {
        media::discard(file.message_id());
    }
    let state = move || match (opened.get(), mine.get()) {
        (true, _) => tr!("Đã xem"),
        (false, true) => tr!("Chưa xem"),
        (false, false) => tr!("Chạm để xem"),
    };
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .child(emblem(move || if opened.get() { icons::EYE_SLASH } else { icons::IMAGE }, mine, look))
        .child(
            view()
                .flex_shrink(1.0)
                .child(line(tr!("Ảnh xem một lần").to_owned(), mine))
                .child(text(state).text_sm().opacity(0.75).text_color(ink(mine))),
        )
}

fn file(attachment: &Attachment, mine: Memo<bool>, look: Memo<Look>) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .child(emblem(|| icons::FILE_TEXT, mine, look))
        .child(
            view()
                .flex_shrink(1.0)
                .child(line(attachment.name.clone(), mine).number_of_lines(2))
                .child(line(tr!("{0} · Chạm để tải", bytes(attachment.size)), mine).text_sm().opacity(0.75)),
        )
}

pub(in crate::pages) fn bytes(size: f64) -> String {
    match size {
        size if size < 1024.0 => format!("{size:.0} B"),
        size if size < 1024.0 * 1024.0 => format!("{:.0} KB", size / 1024.0),
        size => format!("{:.1} MB", size / 1024.0 / 1024.0).replace('.', ","),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_keep_their_proportions_within_the_bubble() {
        assert_eq!(fitted(Some(440.0), Some(220.0)), (220.0, 110.0));
        assert_eq!(fitted(Some(300.0), Some(600.0)), (150.0, 300.0));
        assert_eq!(fitted(Some(5000.0), Some(1.0)), (220.0, 48.0));
        assert_eq!(fitted(None, Some(0.0)), (220.0, 220.0));
    }

    #[test]
    fn an_album_fills_its_lines() {
        assert_eq!(lines(2), [2]);
        assert_eq!(lines(3), [1, 2]);
        assert_eq!(lines(4), [2, 2]);
        assert_eq!(lines(5), [2, 3]);
        assert_eq!(lines(7), [2, 2, 3]);
        assert_eq!(lines(10), [2, 2, 3, 3]);
        assert!((0..40).all(|count| lines(count).iter().sum::<usize>() == count));
    }

    #[test]
    fn sizes_and_times_read_well() {
        assert_eq!((ui::clock(65.9), ui::clock(-1.0)), ("1:05".to_owned(), "0:00".to_owned()));
        assert_eq!((bytes(1_300_000.0), bytes(2048.0)), ("1,2 MB".to_owned(), "2 KB".to_owned()));
    }
}
