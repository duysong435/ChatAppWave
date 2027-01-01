//! What was done in a group: who came and left, and what was changed.

use nsh_base::theme;
use nsh_core::{element::NavPage, prelude::*};

use crate::{
    chat, session,
    language,
    supabase::db::{self, Row},
    ui,
};

pub(crate) fn group_log(conversation: String) -> NavPage {
    let rows = signal(Vec::<Row>::new());
    // `None` until first loaded.
    let more = signal(None::<bool>);
    let (busy, error) = (signal(false), signal(None::<&'static str>));
    let load = {
        let conversation = conversation.clone();
        move || {
            let conversation = conversation.clone();
            ui::attempt(busy, error, async move {
                let mut all = rows.get_untracked();
                let before = all.last().map(|row| row.seq);
                let next = db::events(&session::token().await?, &conversation, before).await?;
                // The page may be closed by now.
                let _ = more.try_set(Some(next.len() == db::PAGE));
                all.extend(next);
                let _ = rows.try_set(all);
                Ok(())
            });
        }
    };
    load();
    ui::titled_page(tr!("Nhật ký nhóm")).child(ui::scroll_body(
        view()
            .child(ui::error_line(error))
            .child(when(
                move || rows.with(Vec::is_empty) && error.get().is_none(),
                move || ui::hint(move || if more.get().is_none() { tr!("Đang tải…") } else { tr!("Chưa có thay đổi nào.") }),
            ))
            .child(view().gap_4().child(each(
                move || rows.get(),
                |row: &Row| row.id.clone(),
                move |row, _| line(&conversation, &row.get_untracked()),
            )))
            .child(when(
                move || !busy.get() && (more.get() == Some(true) || error.get().is_some()),
                move || {
                    let label = move || if error.get().is_some() { tr!("Thử lại") } else { tr!("Xem thêm") };
                    view().items_center().child(ui::text_button(label, load.clone()))
                },
            )),
    ))
}

fn line(conversation: &str, row: &Row) -> impl IntoElement + use<> {
    let named = row.sender.as_ref().map(|sender| sender.display_name.clone());
    let who = match untracked(|| chat::who(conversation, &row.sender_id)) {
        // They left the group; the server may still say who they are.
        name if name.is_empty() => named.clone().unwrap_or_else(|| tr!("Người dùng Wave").to_owned()),
        name => name,
    };
    // Not of "Bạn", which is what the user is called here.
    let (face, user) = (named.unwrap_or_else(|| who.clone()), row.sender_id.clone());
    view()
        .flex_row()
        .gap_3()
        .child(ui::small_avatar(move || face.clone(), move || Some(user.clone()), 36.0))
        .child(
            view()
                .flex_1()
                .gap(px(2.0))
                .child(
                    text(format!("{who} {}", language::event(&row.body)))
                        .text_size(px(16.0))
                        .text_color(move || theme().foreground),
                )
                .child(ui::hint(ui::moment(&row.created_at))),
        )
}
