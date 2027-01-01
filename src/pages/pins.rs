//! The pinned messages of a conversation; a tap goes to where one is.

use nsh_core::{element::NavPage, prelude::*};

use super::search::result;
use crate::{
    session,
    supabase::db::{self, Hit},
    ui,
};

pub(crate) fn pins(conversation: String) -> NavPage {
    let found = signal(None::<Vec<Hit>>);
    let error = signal(None::<&'static str>);
    let load = move || {
        error.set(None);
        let conversation = conversation.clone();
        spawn(async move {
            let list = async { db::pinned(&session::token().await?, &conversation).await }.await;
            match list {
                Ok(list) => drop(found.try_set(Some(list))),
                Err(problem) => drop(error.try_set(Some(problem.message()))),
            }
        });
    };
    load();
    ui::titled_page(tr!("Tin đã ghim")).child(ui::scroll_body(
        view()
            .gap_3()
            .child(ui::error_line(error))
            .child(when(move || error.get().is_some(), move || ui::text_button(tr!("Thử lại"), load.clone())))
            .child(when(move || found.with(Option::is_none) && error.get().is_none(), || ui::hint(tr!("Đang tải…"))))
            .child(when(
                move || found.with(|found| found.as_ref().is_some_and(Vec::is_empty)),
                || ui::hint(tr!("Không còn tin nào được ghim.")),
            ))
            .child(each(
                move || found.get().unwrap_or_default(),
                |hit: &Hit| hit.id.clone(),
                |hit, _| result(hit.get_untracked(), false),
            )),
    ))
}
