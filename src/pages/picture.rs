//! One picture, as large as the screen.

use nsh_core::{element::NavPage, prelude::*};

use crate::{
    media::{self, File},
    supabase::db::Attachment,
    ui,
};

pub(crate) fn picture(attachment: Attachment) -> NavPage {
    media::want(&attachment);
    let shown = computed(move || match media::file(&attachment) {
        File::Here(path) => Some(path),
        _ => None,
    });
    ui::page().title("Ảnh").header(ui::header("Ảnh", true)).child(
        view().flex_1().bg(rgb(0x0000_0000)).child(when(
            move || shown.with(Option::is_some),
            move || {
                image(move || shown.get().unwrap_or_default()).flex_1().object_fit(ResizeMode::Contain)
            },
        )),
    )
}
