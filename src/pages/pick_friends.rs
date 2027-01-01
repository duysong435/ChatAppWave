//! Choosing friends: for a new group, or to add to one.

use std::collections::BTreeSet;

use nsh_base::{button, theme};
use nsh_core::{element::NavPage, prelude::*};

use crate::{
    chat, icons,
    language,
    nav::{self, Route},
    people, session,
    supabase::db::{self, Person, Relation},
    ui,
};

pub(crate) fn pick_friends(group: Option<String>) -> NavPage {
    let is_new = group.is_none();
    let title = if is_new { tr!("Tạo nhóm") } else { tr!("Thêm người") };
    let name = signal(String::new());
    let picked = signal(BTreeSet::<String>::new());
    let busy = signal(false);
    let error = signal(None::<&'static str>);

    let candidates = {
        let group = group.clone();
        move || {
            let inside = group.as_deref().map(chat::members).unwrap_or_default();
            let mut friends = people::all(Relation::Friend);
            friends.retain(|f| !inside.iter().any(|m| m.profile.id == f.profile.id));
            friends
        }
    };
    let none = candidates.clone();
    let submit = move || {
        let group = group.clone();
        let ids: Vec<String> = picked.get_untracked().into_iter().collect();
        let title = name.get_untracked().trim().to_owned();
        dismiss_keyboard();
        ui::attempt(busy, error, async move {
            let token = session::token().await?;
            match group {
                Some(group) => {
                    db::add_members(&token, &group, &ids).await?;
                    chat::refresh_members(&group).await?;
                    nav::pop();
                }
                None => {
                    let group = db::create_group(&token, &title, &ids).await?;
                    chat::refresh_conversations().await?;
                    nav::replace_all(Route::Room(group));
                }
            }
            Ok(())
        });
    };

    ui::titled_page(title).child(ui::scroll_body(
        view()
            .child(is_new.then(|| ui::field(tr!("Tên nhóm"), name).max_length(60_u32)))
            .child(ui::error_line(error))
            .child(ui::section(move || tr!("Chọn bạn bè ({0})", picked.with(BTreeSet::len))))
            .child(when(
                move || none().is_empty(),
                || ui::hint(tr!("Không còn ai để thêm. Hãy kết bạn trước.")),
            ).otherwise(move || {
                ui::card().px(px(14.0)).py_1().child(each(
                    candidates.clone(),
                    |friend: &Person| friend.profile.id.clone(),
                    move |friend, _| friend_row(friend.get_untracked(), picked),
                ))
            }))
            .child(ui::primary_button(
                if is_new { language::either("Tạo nhóm", "Create group") } else { tr!("Thêm vào nhóm") },
                move || {
                    !busy.get()
                        && picked.with(|picked| !picked.is_empty())
                        && (!is_new || name.with(|name| !name.trim().is_empty()))
                },
                submit,
            )),
    ))
}

fn friend_row(friend: Person, picked: Signal<BTreeSet<String>>) -> impl IntoElement {
    let id = friend.profile.id.clone();
    let of = id.clone();
    let chosen = computed(move || picked.with(|picked| picked.contains(&of)));
    let name = untracked(|| people::nickname(&id)).unwrap_or_else(|| friend.profile.display_name.clone());
    button()
        .accessibility_label(move || {
            Some(SharedString::from(if chosen.get() { tr!("{name}, đã chọn", name) } else { name.clone() }))
        })
        .active(|s| s.opacity(0.6))
        .on_press(move || {
            picked.update(|picked| {
                if !picked.remove(&id) {
                    picked.insert(id.clone());
                }
            });
        })
        .child(ui::person_row(&friend.profile, None).child(
            ui::changing_icon(move || if chosen.get() { icons::CHECK_CIRCLE_FILL } else { icons::CIRCLE }, 24.0)
                .text_color(move || if chosen.get() { theme().primary } else { theme().muted_foreground }),
        ))
}
