//! Who in a group has read a message.

use nsh_core::{element::NavPage, prelude::*};

use crate::{
    chat, session,
    supabase::invites::{self, Reader},
    ui,
};

pub(crate) fn readers(conversation: String, message: &str) -> NavPage {
    let page = ui::page().title("Ai đã xem").header(ui::header("Ai đã xem", true));
    let Some((seq, summary)) =
        untracked(|| chat::message(&conversation, message)).and_then(|m| Some((m.seq?, chat::summary(&m))))
    else {
        return page;
    };
    let error = signal(None::<&'static str>);
    let people = signal(None::<Vec<Reader>>);
    spawn(async move {
        let found = async { invites::readers(&session::token().await?, &conversation).await }.await;
        match found {
            Ok(found) => drop(people.try_set(Some(found))),
            Err(problem) => drop(error.try_set(Some(problem.message()))),
        }
    });
    page.child(ui::scroll_body(
        view()
            .child(ui::hint(summary).number_of_lines(2))
            .child(ui::error_line(error))
            .child(dynamic(move || match people.get() {
                Some(people) => told(people, seq).into_element(),
                None if error.get().is_some() => view().into_element(),
                None => ui::hint("Đang tải…").into_element(),
            })),
    ))
}

/// Those who have and those who have not; people who came later are neither.
fn told(people: Vec<Reader>, seq: i64) -> impl IntoElement {
    let me = session::user_id();
    let there = people.into_iter().filter(|p| p.profile.id != me && p.joined_seq < seq);
    let (seen, not): (Vec<_>, Vec<_>) = there.partition(|p| p.last_read_seq >= seq);
    let part = |title: &str, people: Vec<Reader>| {
        view().child(ui::section(format!("{title} ({})", people.len()))).children(
            people.iter().map(|p| ui::person_row(&p.profile, None).into_element()).collect::<Vec<_>>(),
        )
    };
    view().gap_3().child(part("Đã xem", seen)).child(part("Chưa xem", not))
}
