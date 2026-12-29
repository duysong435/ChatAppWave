//! What a bubble shows of a message's file, and what pressing it does.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::{
    icons,
    look::Look,
    media::{self, File},
    nav::{self, Route},
    supabase::db::{Attachment, Kind},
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
            Kind::Image => picture(attachment).into_element(),
            Kind::Voice => voice(&attachment, mine, look).into_element(),
            Kind::File => file(&attachment, mine, look).into_element(),
        },
    })
}

/// Shows the picture, plays the voice, opens the file.
pub(in crate::pages) fn press(attachment: &Attachment, error: Signal<Option<&'static str>>) {
    match (attachment.kind, untracked(|| media::file(attachment))) {
        (Kind::File, _) => {
            let attachment = attachment.clone();
            spawn(async move {
                if let Err(problem) = media::open(&attachment).await {
                    let _ = error.try_set(Some(problem.message()));
                }
            });
        }
        (_, File::Failed) => media::want(attachment),
        (Kind::Image, _) => nav::push(Route::Picture(attachment.clone())),
        (Kind::Voice, File::Here(path)) => media::toggle(attachment.message_id(), &path),
        (Kind::Voice, File::Loading) => {}
    }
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
        .rounded(px(14.0))
        .items_center()
        .justify_center()
        .bg(move || theme().accent)
        .label("Ảnh")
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
                    .rounded(px(14.0))
                },
            )
            .otherwise(move || {
                ui::hint(move || match file.get() {
                    File::Failed => "Không tải được. Chạm để thử lại.",
                    _ => "Đang tải ảnh…",
                })
            }),
        )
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
    let attachment = attachment.clone();
    let words = move || match (media::file(&attachment), media::played(&id)) {
        (File::Failed, _) => "Không tải được. Chạm để thử lại.".to_owned(),
        (File::Loading, _) => format!("{length} · Đang tải…"),
        (_, None) => format!("Tin thoại {length}"),
        (_, Some(now)) => format!("{} / {length}", ui::clock(now.position.as_secs_f64())),
    };
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .child(emblem(sign, mine, look))
        .child(line(words, mine).flex_shrink(1.0))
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
                .child(line(format!("{} · Chạm để tải", bytes(attachment.size)), mine).text_sm().opacity(0.75)),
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
    fn sizes_and_times_read_well() {
        assert_eq!((ui::clock(65.9), ui::clock(-1.0)), ("1:05".to_owned(), "0:00".to_owned()));
        assert_eq!((bytes(1_300_000.0), bytes(2048.0)), ("1,2 MB".to_owned(), "2 KB".to_owned()));
    }
}
