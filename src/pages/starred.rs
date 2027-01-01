//! The messages the user marked with a star; a tap goes to where one is.

use nsh_core::{element::NavPage, prelude::*};

use super::search::result;
use crate::{
    hidden, session, stars,
    supabase::{db::Hit, marks},
    ui,
};

pub(crate) fn starred() -> NavPage {
    let found = signal(None::<Vec<Hit>>);
    let error = signal(None::<&'static str>);
    let load = move || {
        error.set(None);
        spawn(async move {
            let list = async { marks::starred(&session::token().await?).await }.await;
            match list {
                Ok(list) => drop(found.try_set(Some(list))),
                Err(problem) => drop(error.try_set(Some(problem.message()))),
            }
        });
    };
    load();
    // One whose star was taken off meanwhile goes at once.
    let shown = computed(move || {
        let mut list = found.get().unwrap_or_default();
        list.retain(|hit| stars::on(&hit.id) && !hidden::shut(&hit.conversation_id));
        list
    });
    ui::titled_page(tr!("Tin đánh dấu sao")).child(ui::scroll_body(
        view()
            .gap_3()
            .child(ui::error_line(error))
            .child(when(move || error.get().is_some(), move || ui::text_button(tr!("Thử lại"), load)))
            .child(when(move || found.with(Option::is_none) && error.get().is_none(), || ui::hint(tr!("Đang tải…"))))
            .child(when(
                move || found.with(Option::is_some) && shown.with(Vec::is_empty),
                || ui::hint(tr!("Chưa có tin nào. Nhấn giữ một tin nhắn rồi chọn \"Đánh dấu sao\".")),
            ))
            .child(each(move || shown.get(), |hit: &Hit| hit.id.clone(), |hit, _| result(hit.get_untracked(), true))),
    ))
}
