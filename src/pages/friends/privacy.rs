//! Privacy: who sees when the user is here, what strangers may do, and the
//! people the user blocked, with the page that blocks somebody.

use nsh_core::{element::NavPage, prelude::*};

use super::{Actions, Found, group, people_card, search};
use crate::{
    icons,
    nav::{self, Route},
    pages::strangers,
    people::{self, Change},
    supabase::db::{Person, Profile, Relation},
    ui,
};

pub(crate) fn blocked() -> NavPage {
    let error = signal(None::<&'static str>);
    let actions = Actions { busy: signal(false), error };
    // `None` until known: a switch would claim something.
    let shown = signal(None::<bool>);
    ui::attempt(actions.busy, error, async move {
        let _ = shown.try_set(Some(people::activity_shown().await?));
        people::refresh().await
    });
    let show = move |on: bool| {
        ui::attempt(actions.busy, error, async move {
            people::show_activity(on).await?;
            let _ = shown.try_set(Some(on));
            Ok(())
        });
    };
    let activity = when(
        move || shown.get().is_some(),
        move || {
            ui::card()
                .px_4()
                .pt_1()
                .pb_4()
                .child(ui::switch_row(tr!("Trạng thái hoạt động"), move || shown.get() == Some(true), show))
                .child(ui::hint(move || {
                    if shown.get() == Some(true) {
                        tr!("Bạn bè thấy khi bạn đang hoạt động và lần cuối bạn mở app. Tắt đi thì bạn cũng không thấy của họ.")
                    } else {
                        tr!("Bạn bè không thấy khi nào bạn hoạt động, và bạn cũng không thấy của họ.")
                    }
                }))
        },
    );
    ui::titled_page(tr!("Quyền riêng tư")).child(ui::grouped_body(
        view()
            .child(ui::error_line(error))
            .child(activity)
            .child(strangers::switches())
            .child(ui::section(tr!("Chặn")))
            .child(ui::card().child(ui::setting(
                icons::PROHIBIT_FILL,
                ui::tile::RED,
                tr!("Chặn một người"),
                || match people::all(Relation::Blocked).len() {
                    _ if !people::loaded() => String::new(),
                    0 => tr!("Bạn chưa chặn ai").to_owned(),
                    count => tr!("Đang chặn {count} người", count),
                },
                || nav::push(Route::Block),
            )))
            .child(ui::hint(
                tr!("Người bị chặn không nhắn tin, gọi hay kết bạn với bạn được, và không được báo là đã bị chặn. Bỏ chặn không tự kết bạn lại."),
            ))
            .child(group(tr!("Đã chặn"), Relation::Blocked, actions)),
    ))
}

/// Choosing whom to block: a friend, who asked to be one, or anybody a search
/// finds.
pub(crate) fn block() -> NavPage {
    let query = signal(String::new());
    let error = signal(None::<&'static str>);
    let actions = Actions { busy: signal(false), error };
    let (found, searching) = search(query, error);
    spawn(async move {
        if let Err(problem) = people::refresh().await {
            let _ = error.try_set(Some(problem.message()));
        }
    });

    let known = move |title: &'static str, relation: Relation| {
        when(
            move || !people::all(relation).is_empty(),
            move || {
                view().gap_2().child(ui::section(title)).child(people_card().child(each(
                    move || people::all(relation),
                    |person: &Person| person.profile.id.clone(),
                    move |person, _| choice(person.get_untracked().profile, None, actions),
                )))
            },
        )
    };
    ui::titled_page(tr!("Chặn một người")).child(ui::grouped_body(
        view()
            .child(ui::search_field(tr!("Tên người dùng hoặc số điện thoại"), query))
            .child(ui::error_line(error))
            .child(
                when(searching, move || {
                    view()
                        .child(when(
                            move || found.with(|f| f.as_ref().is_some_and(Vec::is_empty)),
                            || ui::hint(tr!("Không tìm thấy ai.")),
                        ))
                        .child(when(
                            move || found.with(|f| f.as_ref().is_some_and(|f| !f.is_empty())),
                            move || {
                                people_card().child(each(
                                    move || found.get().unwrap_or_default(),
                                    |(person, _): &Found| person.id.clone(),
                                    move |found, _| {
                                        let (person, note) = found.get_untracked();
                                        choice(person, note, actions)
                                    },
                                ))
                            },
                        ))
                })
                .otherwise(move || {
                    view()
                        .gap_3()
                        .child(known(tr!("Lời mời kết bạn"), Relation::Incoming))
                        .child(known(tr!("Bạn bè"), Relation::Friend))
                }),
            ),
    ))
}

/// Somebody to block, or to unblock when a search found them blocked.
fn choice(person: Profile, note: Option<String>, actions: Actions) -> impl IntoElement {
    let id = person.id.clone();
    let blocked = computed(move || people::relation(&id) == Some(Relation::Blocked));
    view().child(dynamic(move || {
        let row = ui::person_row(&person, note.as_deref());
        let person = person.clone();
        let button = if blocked.get() {
            ui::pill_button(tr!("Bỏ chặn"), false, move || actions.change(&person.id, Change::Unblock)).into_element()
        } else {
            ui::pill_button(tr!("Chặn"), false, move || {
                let person = person.clone();
                dismiss_keyboard();
                ui::attempt(actions.busy, actions.error, async move {
                    let name = people::nickname(&person.id).unwrap_or(person.display_name);
                    let question = tr!("Chặn {name}? Hai bạn sẽ không nhắn tin được và không còn là bạn bè.", name);
                    if ui::confirm(&question, tr!("Chặn")).await {
                        people::change(&person.id, Change::Block).await?;
                        // Back to the list, which now has them.
                        nav::close(&Route::Block);
                    }
                    Ok(())
                });
            })
            .into_element()
        };
        row.child(button).into_element()
    }))
}
