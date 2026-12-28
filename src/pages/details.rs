//! About a conversation: a group's name and members, or the other person.

use nsh_core::{element::NavPage, prelude::*};

use crate::{
    chat,
    nav::{self, Route},
    people::{self, Change},
    session,
    supabase::db::{self, Conversation, Member, Relation},
    ui,
};

#[derive(Clone, Copy)]
struct Status {
    busy: Signal<bool>,
    error: Signal<Option<&'static str>>,
}

pub(crate) fn details(conversation: String) -> NavPage {
    let status = Status { busy: signal(false), error: signal(None) };
    let page = ui::page().title("Chi tiết").header(ui::header("Chi tiết", true));
    let Some(of) = untracked(|| chat::conversation(&conversation)) else {
        return page;
    };
    let content = if of.is_group { group(of, status) } else { direct(of, status) };
    page.child(ui::scroll_body(content))
}

fn group(of: Conversation, status: Status) -> View {
    let Status { busy, error } = status;
    let id = SharedString::from(of.id);
    let name = signal(of.title);
    // Follows a handover of the group.
    let is_owner = {
        let id = id.clone();
        computed(move || chat::conversation(&id).is_some_and(|c| c.is_owner))
    };
    {
        let id = id.clone();
        ui::attempt(busy, error, async move { chat::refresh_members(&id).await });
    }
    let rename = {
        let id = id.clone();
        move || {
            let id = id.clone();
            dismiss_keyboard();
            ui::attempt(busy, error, async move {
                let title = name.get_untracked().trim().to_owned();
                db::rename_group(&session::token().await?, &id, &title).await?;
                chat::refresh_conversations().await
            });
        }
    };
    let add = {
        let id = id.clone();
        move || nav::push(Route::PickFriends(Some(id.to_string())))
    };
    let leave = {
        let id = id.clone();
        move || remove(id.clone(), session::user_id(), "Rời nhóm này?", "Rời nhóm", status)
    };
    let (count, list, row) = (id.clone(), id.clone(), id);
    view()
        .child(ui::error_line(error))
        .child(
            when(is_owner, move || {
                view()
                    .gap_3()
                    .child(ui::field("Tên nhóm", name).max_length(60_u32))
                    .child(ui::primary_button(
                        "Đổi tên nhóm",
                        move || !busy.get() && name.with(|name| !name.trim().is_empty()),
                        rename.clone(),
                    ))
            }),
        )
        .child(ui::section(move || format!("Thành viên ({})", chat::members(&count).len())))
        .child(each(
            move || chat::members(&list),
            |member: &Member| (member.profile.id.clone(), member.is_owner),
            move |member, _| member_row(row.clone(), member.get_untracked(), is_owner, status),
        ))
        .child(view().items_center().pt_4().child(ui::text_button("Thêm người", add)))
        .child(view().items_center().child(ui::text_button("Rời nhóm", leave)))
}

fn member_row(
    group: SharedString,
    member: Member,
    is_owner: Memo<bool>,
    status: Status,
) -> impl IntoElement {
    let me = member.profile.id == session::user_id();
    let note = match (member.is_owner, me) {
        (true, _) => Some("trưởng nhóm"),
        (_, true) => Some("bạn"),
        _ => None,
    };
    let row = ui::person_row(&member.profile, note);
    let id = member.profile.id;
    row.child(when(
        move || is_owner.get() && !me,
        move || {
            let (group, id) = (group.clone(), id.clone());
            ui::text_button("Xóa", move || {
                remove(group.clone(), id.clone(), "Xóa người này khỏi nhóm?", "Xóa", status);
            })
        },
    ))
}

/// Takes a member out, or the user themselves; asks first.
fn remove(
    group: SharedString,
    user_id: String,
    question: &'static str,
    action: &'static str,
    Status { busy, error }: Status,
) {
    ui::attempt(busy, error, async move {
        if !ui::confirm(question, action).await {
            return Ok(());
        }
        db::remove_member(&session::token().await?, &group, &user_id).await?;
        if user_id != session::user_id() {
            chat::refresh_members(&group).await?;
        }
        // Last: having left, it closes this page.
        chat::refresh_conversations().await
    });
}

fn direct(of: Conversation, Status { busy, error }: Status) -> View {
    let content = view().child(ui::error_line(error)).child(ui::section(of.title));
    // Their account may be gone.
    let Some(peer) = of.peer_id else {
        return content;
    };
    let relation = {
        let peer = peer.clone();
        computed(move || people::relation(&peer))
    };
    content.child(view().items_start().child(dynamic(move || {
        let change = |label: &'static str, question: Option<&'static str>, change: Change| {
            let peer = peer.clone();
            ui::text_button(label, move || {
                let peer = peer.clone();
                ui::attempt(busy, error, async move {
                    match question {
                        Some(question) if !ui::confirm(question, label).await => Ok(()),
                        _ => people::change(&peer, change).await,
                    }
                });
            })
        };
        let block = || {
            change("Chặn", Some("Chặn người này? Hai bạn sẽ không nhắn tin được."), Change::Block)
        };
        match relation.get() {
            None => view().child(change("Kết bạn", None, Change::Add)).child(block()),
            Some(Relation::Friend) => view()
                .child(change("Xóa bạn", Some("Xóa người này khỏi bạn bè?"), Change::Remove))
                .child(block()),
            Some(Relation::Incoming) => {
                view().child(change("Đồng ý kết bạn", None, Change::Add)).child(block())
            }
            Some(Relation::Outgoing) => {
                view().child(change("Hủy lời mời", None, Change::Remove)).child(block())
            }
            Some(Relation::Blocked) => view().child(change("Bỏ chặn", None, Change::Unblock)),
        }
        .into_element()
    })))
}
