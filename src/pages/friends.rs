//! Friends: find people, answer requests, open a chat.

mod contacts;
mod nearby;
mod person;
mod privacy;

pub(crate) use contacts::from_contacts;
pub(in crate::pages) use contacts::settings_button;
pub(crate) use nearby::nearby;
pub(crate) use person::{my_code, person};
pub(crate) use privacy::{block, blocked};

use std::time::Duration;

use nsh_core::prelude::*;

use super::birthday;
use crate::{
    chat, contacts as address_book, icons,
    nav::{self, Route},
    nearby as location,
    people::{self, Change},
    phone, push, session,
    supabase::{
        ApiError,
        db::{self, Person, Profile, Relation},
        phones,
    },
    ui,
};

/// Somebody a search found, and a note on them.
type Found = (Profile, Option<String>);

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

/// Whose name starts with `prefix`, after who gave `phone` as theirs, with a
/// note on how they were found.
async fn find(prefix: &str, phone: Option<String>) -> Result<Vec<Found>, ApiError> {
    let token = session::token().await?;
    let mut found: Vec<Found> = match phone {
        Some(phone) => phones::find(&token, &[phone])
            .await?
            .into_iter()
            .map(|found| (found.profile, Some(tr!("số chưa xác minh").to_owned())))
            .collect(),
        None => Vec::new(),
    };
    let me = session::user_id();
    for person in db::find_users(&token, prefix).await? {
        if person.id != me && found.iter().all(|(other, _)| other.id != person.id) {
            found.push((person, None));
        }
    }
    people::learn_pictures(found.iter().map(|(p, _)| (p.id.clone(), p.avatar_path.clone())));
    Ok(found)
}

/// Searches for `query` as it is typed. Gives who was found, `None` until that is
/// known, and whether there is enough to search for.
fn search(
    query: Signal<String>,
    error: Signal<Option<&'static str>>,
) -> (Signal<Option<Vec<Found>>>, Memo<bool>) {
    let found = signal(None::<Vec<Found>>);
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
            let phone = query.with_untracked(|query| phone::normalize(query));
            match find(&prefix, phone).await {
                Ok(list) => {
                    error.set(None);
                    found.set(Some(list));
                }
                Err(problem) => error.set(Some(problem.message())),
            }
        });
    });
    let searching = computed(move || prefix.with(|prefix| prefix.len() >= 2));
    (found, searching)
}

pub(crate) fn friends() -> impl IntoElement {
    let query = signal(String::new());
    let error = signal(None::<&'static str>);
    let actions = Actions { busy: signal(false), error };

    spawn(async move {
        if let Err(problem) = people::refresh().await {
            error.set(Some(problem.message()));
        }
    });

    // The user sees the requests here.
    effect(|| {
        for person in people::all(Relation::Incoming) {
            push::dismiss(&person.profile.id);
        }
    });

    let (found, searching) = search(query, error);

    ui::tab_body(
        view()
            .child(
                ui::search_field(tr!("Tên người dùng hoặc số điện thoại"), query),
            )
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
                            move || people_card().child(each(
                                move || found.get().unwrap_or_default(),
                                |(person, _): &Found| person.id.clone(),
                                move |found, _| {
                                    let (person, note) = found.get_untracked();
                                    found_row(person, note, actions)
                                },
                            )),
                        ))
                })
                .otherwise(move || {
                    view()
                        .gap_3()
                        .child(ui::card().child(ui::setting(
                            icons::QR_CODE_FILL,
                            ui::tile::BLUE,
                            tr!("Mã QR của tôi"),
                            || tr!("Đưa người khác quét để kết bạn").to_owned(),
                            || nav::push(Route::MyCode),
                        )).child(when(
                            || address_book::AVAILABLE,
                            || {
                                ui::setting(
                                    icons::ADDRESS_BOOK_FILL,
                                    ui::tile::GREEN,
                                    tr!("Tìm bạn từ danh bạ"),
                                    || tr!("Xem ai trong danh bạ đã dùng Wave").to_owned(),
                                    || nav::push(Route::Contacts),
                                )
                            },
                        )).child(when(
                            || location::AVAILABLE,
                            || {
                                ui::setting(
                                    icons::MAP_PIN_FILL,
                                    ui::tile::ORANGE,
                                    tr!("Tìm quanh đây"),
                                    || tr!("Kết bạn với người ở gần bạn").to_owned(),
                                    || nav::push(Route::Nearby),
                                )
                            },
                        )))
                        .child(birthday::soon(move |user| actions.open_chat(user)))
                        .child(group(tr!("Lời mời kết bạn"), Relation::Incoming, actions))
                        .child(group(tr!("Bạn bè"), Relation::Friend, actions))
                        .child(group(tr!("Đã gửi lời mời"), Relation::Outgoing, actions))
                        .child(group(tr!("Đã chặn"), Relation::Blocked, actions))
                        .child(when(
                            || people::loaded() && people::all(Relation::Friend).is_empty(),
                            || ui::hint(tr!("Chưa có bạn bè. Tìm bằng tên người dùng hoặc số điện thoại ở trên.")),
                        ))
                }),
            ),
    )
}

/// Holds rows of people.
fn people_card() -> View {
    ui::card().px(px(14.0)).py_1()
}

/// The people in one relation; nothing while there are none.
fn group(title: &'static str, relation: Relation, actions: Actions) -> impl IntoElement {
    when(
        move || !people::all(relation).is_empty(),
        move || {
            view().gap_2().child(ui::section(title)).child(people_card().child(each(
                move || people::all(relation),
                |person: &Person| person.profile.id.clone(),
                move |person, _| {
                    let person = person.get_untracked().profile;
                    let row = ui::person_row(&person, None);
                    let row = if relation == Relation::Friend {
                        let user = person.id.clone();
                        row.label(SharedString::from(tr!("Trang của {0}", person.display_name)))
                            .on_press(move || nav::push(Route::Wall(user.clone())))
                    } else {
                        row
                    };
                    buttons(row, person.id, Some(relation), actions)
                },
            )))
        },
    )
}

/// A search result: its buttons follow the relation as it changes.
fn found_row(person: Profile, note: Option<String>, actions: Actions) -> impl IntoElement {
    let id = person.id.clone();
    let relation = computed(move || people::relation(&id));
    view().child(dynamic(move || {
        let relation = relation.get();
        let note = match relation {
            Some(Relation::Outgoing) => Some(tr!("đã gửi lời mời")),
            _ => note.as_deref(),
        };
        let user = person.id.clone();
        let row = ui::person_row(&person, note)
            .label(SharedString::from(tr!("Trang của {0}", person.display_name)))
            .on_press(move || nav::push(Route::Wall(user.clone())));
        buttons(row, person.id.clone(), relation, actions).into_element()
    }))
}

fn buttons(row: View, id: String, relation: Option<Relation>, actions: Actions) -> View {
    let change = |label: &'static str, main: bool, change: Change| {
        let id = id.clone();
        ui::pill_button(label, main, move || actions.change(&id, change))
    };
    match relation {
        None => row.child(change(tr!("Kết bạn"), true, Change::Add)),
        Some(Relation::Incoming) => {
            row.child(change(tr!("Từ chối"), false, Change::Remove)).child(change(tr!("Đồng ý"), true, Change::Add))
        }
        Some(Relation::Outgoing) => row.child(change(tr!("Hủy"), false, Change::Remove)),
        Some(Relation::Blocked) => row.child(change(tr!("Bỏ chặn"), false, Change::Unblock)),
        Some(Relation::Friend) => {
            row.child(ui::round_button(icons::CHAT_CIRCLE_FILL, tr!("Nhắn tin"), move || actions.open_chat(&id)))
        }
    }
}
