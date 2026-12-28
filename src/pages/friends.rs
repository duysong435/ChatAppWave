//! Friends: find people, answer requests, open a chat.

use std::time::Duration;

use nsh_core::{element::NavPage, prelude::*};

use crate::{
    chat,
    nav::{self, Route},
    people::{self, Change},
    session,
    supabase::db::{self, Person, Profile, Relation},
    ui,
};

/// What a page of people needs to act on them.
#[derive(Clone, Copy)]
struct Actions {
    busy: Signal<bool>,
    error: Signal<Option<&'static str>>,
}

impl Actions {
    fn change(self, id: &str, change: Change) {
        let id = id.to_owned();
        ui::attempt(self.busy, self.error, async move { people::change(&id, change).await });
    }

    fn open_chat(self, id: &str) {
        let id = id.to_owned();
        dismiss_keyboard();
        ui::attempt(self.busy, self.error, async move {
            let conversation = db::start_direct_chat(&session::token().await?, &id).await?;
            chat::refresh_conversations().await?;
            nav::replace_all(Route::Room(conversation));
            Ok(())
        });
    }
}

pub(crate) fn friends() -> NavPage {
    let query = signal(String::new());
    let found = signal(None::<Vec<Profile>>);
    let error = signal(None::<&'static str>);
    let actions = Actions { busy: signal(false), error };

    spawn(async move {
        if let Err(problem) = people::refresh().await {
            error.set(Some(problem.message()));
        }
    });

    // Only what a username can hold, which also keeps the filter's syntax out.
    let prefix = computed(move || {
        query.with(|q| {
            q.to_lowercase()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect::<String>()
        })
    });
    // A rerun cancels the search before it.
    effect(move || {
        let prefix = prefix.get();
        found.set(None);
        if prefix.len() < 2 {
            return;
        }
        spawn(async move {
            timer(Duration::from_millis(300)).await;
            let result = async { db::find_users(&session::token().await?, &prefix).await }.await;
            match result {
                Ok(mut list) => {
                    let me = session::user_id();
                    list.retain(|person| person.id != me);
                    found.set(Some(list));
                }
                Err(problem) => error.set(Some(problem.message())),
            }
        });
    });
    let searching = computed(move || prefix.with(|prefix| prefix.len() >= 2));

    ui::page().title("Bạn bè").header(ui::header("Bạn bè", true)).child(ui::scroll_body(
        view()
            .child(
                ui::field("Tìm theo tên người dùng", query)
                    .auto_capitalize(AutoCapitalize::None)
                    .auto_correct(false),
            )
            .child(ui::error_line(error))
            .child(
                when(searching, move || {
                    view()
                        .child(when(
                            move || found.with(|f| f.as_ref().is_some_and(Vec::is_empty)),
                            || ui::hint("Không tìm thấy ai."),
                        ))
                        .child(each(
                            move || found.get().unwrap_or_default(),
                            |person: &Profile| person.id.clone(),
                            move |person, _| found_row(person.get_untracked(), actions),
                        ))
                })
                .otherwise(move || {
                    view()
                        .child(group("Lời mời kết bạn", Relation::Incoming, actions))
                        .child(group("Bạn bè", Relation::Friend, actions))
                        .child(group("Đã gửi lời mời", Relation::Outgoing, actions))
                        .child(group("Đã chặn", Relation::Blocked, actions))
                        .child(when(
                            || people::loaded() && people::all(Relation::Friend).is_empty(),
                            || ui::hint("Chưa có bạn bè. Tìm bằng tên người dùng ở trên."),
                        ))
                }),
            ),
    ))
}

/// The people in one relation; nothing while there are none.
fn group(title: &'static str, relation: Relation, actions: Actions) -> impl IntoElement {
    when(
        move || !people::all(relation).is_empty(),
        move || {
            view().child(ui::section(title)).child(each(
                move || people::all(relation),
                |person: &Person| person.profile.id.clone(),
                move |person, _| {
                    let person = person.get_untracked().profile;
                    let row = ui::person_row(&person, None);
                    buttons(row, person.id, Some(relation), actions)
                },
            ))
        },
    )
}

/// A search result: its buttons follow the relation as it changes.
fn found_row(person: Profile, actions: Actions) -> impl IntoElement {
    let id = person.id.clone();
    let relation = computed(move || people::relation(&id));
    view().child(dynamic(move || {
        let relation = relation.get();
        let note = (relation == Some(Relation::Outgoing)).then_some("đã gửi lời mời");
        buttons(ui::person_row(&person, note), person.id.clone(), relation, actions).into_element()
    }))
}

fn buttons(row: View, id: String, relation: Option<Relation>, actions: Actions) -> View {
    let change = |label: &'static str, change: Change| {
        let id = id.clone();
        ui::text_button(label, move || actions.change(&id, change))
    };
    match relation {
        None => row.child(change("Kết bạn", Change::Add)),
        Some(Relation::Incoming) => {
            row.child(change("Từ chối", Change::Remove)).child(change("Đồng ý", Change::Add))
        }
        Some(Relation::Outgoing) => row.child(change("Hủy", Change::Remove)),
        Some(Relation::Blocked) => row.child(change("Bỏ chặn", Change::Unblock)),
        Some(Relation::Friend) => {
            row.child(ui::text_button("Nhắn tin", move || actions.open_chat(&id)))
        }
    }
}
