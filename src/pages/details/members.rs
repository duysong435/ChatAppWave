//! Everybody in a group: who leads it, what one of them may do unlike the others, and
//! what the user can do about them.

use nsh_base::{alert_dialog, theme};
use nsh_core::{element::NavPage, prelude::*};

use super::{Status, group::remove};
use crate::{
    chat, icons,
    language,
    nav::{self, Route},
    pages::chats::plain,
    people::{self, Change},
    session,
    supabase::db::{self, Conversation, Member, Relation, Rights, Rules},
    ui,
};

/// Where the names of the members start: after a picture.
const NAME_LEFT: f32 = ui::FACE + 12.0;

/// How many are in the group: as the list of chats says it until they are here.
pub(super) fn count(id: &str) -> usize {
    match chat::members(id).len() {
        0 => chat::conversation(id).and_then(|of| usize::try_from(of.member_count).ok()).unwrap_or_default(),
        here => here,
    }
}

/// What the members are found and ordered by.
fn name(member: &Member) -> String {
    people::nickname(&member.profile.id).unwrap_or_else(|| member.profile.display_name.clone())
}

/// Whether what the user looks for is in a name of theirs; `wanted` is plain.
fn is_found(member: &Member, wanted: &str) -> bool {
    [name(member), member.profile.display_name.clone(), member.profile.username.clone()]
        .iter()
        .any(|name| plain(name).contains(wanted))
}

pub(crate) fn members(group: String) -> NavPage {
    let status = Status { busy: signal(false), error: signal(None) };
    let id = SharedString::from(group);
    let of = {
        let id = id.clone();
        computed(move || chat::conversation(&id))
    };
    // Not `busy`: what is done with somebody must not wait for it.
    let loading = signal(false);
    let load = {
        let id = id.clone();
        move || {
            let id = id.clone();
            ui::attempt(loading, status.error, async move { chat::refresh_members(&id).await });
        }
    };
    load();
    let query = signal(String::new());
    let all = {
        let id = id.clone();
        computed(move || {
            let mut all = chat::members(&id);
            all.sort_by_cached_key(|member| (!member.is_owner, !member.is_admin, plain(&name(member))));
            all
        })
    };
    let shown = computed(move || {
        let wanted = query.with(|query| plain(query.trim()));
        all.with(|all| all.iter().filter(|member| is_found(member, &wanted)).cloned().collect::<Vec<_>>())
    });
    let can_add = computed(move || of.with(|of| of.as_ref().is_some_and(Conversation::can_add)));
    let add = {
        let id = id.clone();
        move || {
            let id = id.clone();
            view().child(when(can_add, move || {
                let id = id.clone();
                ui::icon_button(icons::USER_PLUS, tr!("Thêm người"), move || nav::push(Route::PickFriends(Some(id.to_string()))))
            }))
        }
    };
    let count_of = id.clone();
    ui::titled_page(tr!("Thành viên")).header_right(add()).child(
        view()
            .flex_1()
            .bg(move || theme().secondary)
            // Stays while the list scrolls: also what went wrong with somebody far down.
            .child(
                view().px_4().pt_3().pb_2().gap_2().child(ui::search_field(tr!("Tìm thành viên"), query)).child(ui::error_line(status.error)),
            )
            .child(ui::grouped_body(
                view()
                    .gap_3()
                    .child(ui::section(move || tr!("Thành viên ({0})", count(&count_of))))
                    .child(when(
                        move || shown.with(|shown| !shown.is_empty()),
                        move || {
                            let id = id.clone();
                            ui::card().px_4().py_2().child(each(
                                move || shown.get(),
                                |member: &Member| {
                                    let Member { profile, is_owner, is_admin, rights, tag, .. } = member;
                                    (profile.id.clone(), *is_owner, *is_admin, *rights, tag.clone())
                                },
                                move |member, _| member_row(id.clone(), member.get_untracked(), of, status),
                            ))
                        },
                    ))
                    .child(when(
                        move || shown.with(Vec::is_empty),
                        move || {
                            let load = load.clone();
                            view()
                                .items_center()
                                .p_4()
                                .child(ui::hint(move || match all.with(Vec::is_empty) {
                                    false => tr!("Không có thành viên nào tên như vậy."),
                                    true if loading.get() => tr!("Đang tải…"),
                                    true => "",
                                }))
                                .child(when(
                                    move || all.with(Vec::is_empty) && status.error.get().is_some(),
                                    move || ui::text_button(tr!("Thử lại"), load.clone()),
                                ))
                        },
                    )),
            )),
    )
}

/// Asks a member to be friends, or accepts their request; nothing for a friend.
fn befriend(user: String, status: Status) -> impl IntoElement {
    let relation = {
        let user = user.clone();
        computed(move || people::loaded().then(|| people::relation(&user)))
    };
    dynamic(move || {
        let ask = |icon: &'static str, label: &'static str| {
            let user = user.clone();
            ui::icon_button(icon, label, move || {
                let user = user.clone();
                ui::attempt(status.busy, status.error, async move { people::change(&user, Change::Add).await });
            })
            .into_element()
        };
        match relation.get() {
            Some(None) => ask(icons::USER_PLUS, tr!("Kết bạn")),
            Some(Some(Relation::Incoming)) => ask(icons::CHECK, tr!("Đồng ý kết bạn")),
            Some(Some(Relation::Outgoing)) => ui::hint(tr!("Đã mời")).into_element(),
            _ => view().into_element(),
        }
    })
}

/// What an ordinary member may do unlike the others; empty: nothing.
fn exceptions(rights: Rights, rules: Rules) -> String {
    let (add, edit) = (rights.add(rules), rights.edit(rules));
    let mut told = Vec::new();
    if add != rules.members_add {
        told.push(if add { tr!("Được thêm người") } else { tr!("Không được thêm người") });
    }
    if edit != rules.members_edit {
        told.push(if edit { tr!("Được sửa nhóm") } else { tr!("Không được sửa nhóm") });
    }
    told.join(" · ")
}

fn member_row(
    group: SharedString,
    member: Member,
    of: Memo<Option<Conversation>>,
    status: Status,
) -> impl IntoElement {
    let me = member.profile.id == session::user_id();
    let note = match (member.is_owner, member.is_admin, me) {
        (true, ..) => Some(tr!("trưởng nhóm")),
        (_, true, _) => Some(tr!("phó nhóm")),
        (.., true) => Some(tr!("bạn")),
        _ => None,
    };
    let opens = member.profile.id.clone();
    let row = ui::person_row(&member.profile, note)
        .label(SharedString::from(tr!("Trang của {0}", untracked(|| name(&member)))))
        .on_press(move || nav::push(Route::Wall(opens.clone())))
        .child((!me).then(|| befriend(member.profile.id.clone(), status)));
    let ordinary = !member.is_owner && !member.is_admin;
    let (rights, tag) = (member.rights, member.tag.clone());
    let told = computed(move || {
        let rules = of.with(|of| of.as_ref().map(|of| of.rules));
        let apart = rules.filter(|_| ordinary).map(|rules| exceptions(rights, rules));
        let told = [tag.clone(), apart.filter(|apart| !apart.is_empty())];
        told.into_iter().flatten().collect::<Vec<_>>().join(" · ")
    });
    let row = row.child(when(
        move || {
            let (owner, admin) = of.with(|of| of.as_ref().map_or((false, false), |of| (of.is_owner, of.is_admin)));
            !me && (owner || admin && ordinary)
        },
        move || {
            let (group, member) = (group.clone(), member.clone());
            ui::pill_button(tr!("Quản lý"), false, move || {
                // What the owner decides by; others do not set rights.
                let rules = of.with_untracked(|of| of.as_ref().filter(|of| of.is_owner).map(|of| of.rules));
                spawn(manage(group.clone(), member.clone(), rules, status));
            })
        },
    ));
    // Under the row: beside the button there is no room for it.
    view().child(row).child(when(
        move || told.with(|told| !told.is_empty()),
        move || ui::hint(move || told.get()).mt(px(-8.0)).pl(px(NAME_LEFT)).pb_2(),
    ))
}

/// What the user can do about a member; the group's rules when they own it.
async fn manage(group: SharedString, member: Member, rules: Option<Rules>, status: Status) {
    let Status { busy, error } = status;
    let user = member.profile.id;
    let name = untracked(|| people::nickname(&user)).unwrap_or(member.profile.display_name);
    let admin = member.is_admin;
    let mut menu = alert_dialog().title(name.clone()).action_sheet();
    let may = rules.map(|rules| (member.rights.add(rules), member.rights.edit(rules)));
    if let Some((add, edit)) = may {
        if !admin {
            menu = menu
                .action("add", if add { tr!("Không cho thêm người") } else { tr!("Cho thêm người") })
                .action("edit", if edit { tr!("Không cho sửa nhóm") } else { tr!("Cho sửa nhóm") });
        }
        menu = menu
            .action("admin", if admin { tr!("Thôi làm phó nhóm") } else { tr!("Chọn làm phó nhóm") })
            .action("transfer", tr!("Chuyển quyền trưởng nhóm"));
    }
    menu = menu.action("tag", if member.tag.is_some() { language::either("Sửa nhãn", "Edit tag") } else { tr!("Đặt nhãn") });
    let Ok(answer) = menu.destructive("remove", tr!("Xóa khỏi nhóm")).cancel("cancel", tr!("Hủy")).show().await else {
        return;
    };
    let set = |rights: Rights| {
        let (group, user) = (group.clone(), user.clone());
        ui::attempt(busy, error, async move {
            db::set_member_rights(&session::token().await?, &group, &user, rights).await?;
            chat::refresh_members(&group).await
        });
    };
    match answer.action.as_deref() {
        Some("add") => set(Rights { may_add: may.map(|(add, _)| !add), may_edit: None }),
        Some("edit") => set(Rights { may_add: None, may_edit: may.map(|(_, edit)| !edit) }),
        Some("admin") => ui::attempt(busy, error, async move {
            db::set_group_admin(&session::token().await?, &group, &user, !admin).await?;
            chat::refresh_members(&group).await
        }),
        Some("transfer") => ui::attempt(busy, error, async move {
            if !ui::confirm(&tr!("Chuyển quyền trưởng nhóm cho {name}? Bạn sẽ là phó nhóm.", name), tr!("Chuyển")).await {
                return Ok(());
            }
            db::transfer_group(&session::token().await?, &group, &user).await?;
            chat::refresh_members(&group).await?;
            chat::refresh_conversations().await
        }),
        Some("tag") => nav::push(Route::MemberTag(group.to_string(), user)),
        Some("remove") => remove(group, user, tr!("Xóa người này khỏi nhóm?"), language::either("Xóa", "Remove"), status),
        _ => {}
    }
}
