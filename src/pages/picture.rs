//! One picture, as large as the screen; also one that is seen once.

use nsh_core::{element::NavPage, prelude::*};

use crate::{
    chat,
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
    ui::titled_page("Ảnh").child(
        view().flex_1().bg(rgb(0x0000_0000)).child(when(
            move || shown.with(Option::is_some),
            move || {
                image(move || shown.get().unwrap_or_default()).flex_1().object_fit(ResizeMode::Contain)
            },
        )),
    )
}

/// Opens a picture that is seen once. Its file goes when the page does.
pub(crate) fn once(conversation: String, message: String) -> NavPage {
    let page = ui::titled_page("Ảnh xem một lần");
    let Some(attachment) = untracked(|| chat::message(&conversation, &message)).and_then(|m| m.attachment) else {
        return page;
    };
    let error = signal(None::<&'static str>);
    let file = {
        let attachment = attachment.clone();
        computed(move || media::file(&attachment))
    };
    {
        let (id, attachment) = (message.clone(), attachment.clone());
        spawn(async move {
            match chat::open_once(&conversation, &id).await {
                Ok(()) => media::want(&attachment),
                Err(problem) => drop(error.try_set(Some(problem.message()))),
            }
        });
    }
    cleanup(move || media::forget(&message));
    page.child(
        view().flex_1().items_center().justify_center().bg(rgb(0x0000_0000)).child(dynamic(move || {
            if error.get().is_some() {
                return ui::error_line(error).into_element();
            }
            match file.get() {
                File::Here(path) => {
                    image(move || path.clone()).w_full().flex_1().object_fit(ResizeMode::Contain).into_element()
                }
                File::Loading => ui::hint("Đang tải ảnh…").into_element(),
                File::Failed => {
                    let attachment = attachment.clone();
                    ui::text_button("Không tải được. Chạm để thử lại.", move || media::want_again(&attachment)).into_element()
                }
            }
        })),
    )
}
