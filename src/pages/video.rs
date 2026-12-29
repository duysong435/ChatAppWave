//! One video, as large as the screen.

use nsh_core::{element::NavPage, prelude::*};

use crate::{
    media::{self, File},
    supabase::db::Attachment,
    ui,
};

pub(crate) fn video(attachment: Attachment) -> NavPage {
    media::want(&attachment);
    let failed = signal(false);
    let file = computed(move || media::file(&attachment));
    ui::page().title("Video").header(ui::header("Video", true)).child(
        view().flex_1().items_center().justify_center().bg(rgb(0x0000_0000)).child(dynamic(move || {
            let words = match file.get() {
                File::Here(path) if !failed.get() => {
                    return nsh_core::prelude::video(path)
                        .controls(true)
                        .on_error(move |error: &str| {
                            log::warn!("a video does not play: {error}");
                            failed.set(true);
                        })
                        .w_full()
                        .flex_1()
                        .into_element();
                }
                File::Here(_) => "Máy này không phát được video.",
                File::Loading => "Đang tải video…",
                File::Failed => "Không tải được video.",
            };
            text(words).text_color(rgb(0x00ff_ffff)).into_element()
        })),
    )
}
