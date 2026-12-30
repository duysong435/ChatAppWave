//! A group: its picture, name and description, its people and its rules.

use nsh_base::{alert_dialog, theme};
use nsh_core::{
    geometry::DevicePixels,
    picker::{PickRequest, PickedFile},
    prelude::*,
};

use super::Status;
use crate::{
    chat,
    nav::{self, Route},
    people, session,
    supabase::{
        ApiError,
        db::{self, Conversation, Member, Rights, Rules},
        storage::{self, Bucket},
    },
    ui,
};

/// The longer side of a group's picture.
const PICTURE_SIZE: i32 = 512;
/// Where the names of the members start: after a picture.
const NAME_LEFT: f32 = ui::FACE + 12.0;

/// `settings` come before the people, who may be many.
pub(super) fn group(conversation: Conversation, settings: View, status: Status) -> View {
    let Status { busy, error } = status;
    let id = SharedString::from(conversation.id.clone());
    // Follows what others change.
    let of = {
        let id = id.clone();
        computed(move || chat::conversation(&id))
    };
    let is_owner = computed(move || of.with(|of| of.as_ref().is_some_and(|of| of.is_owner)));
    let can_add = computed(move || of.with(|of| of.as_ref().is_some_and(Conversation::can_add)));
    {
        let id = id.clone();
        ui::attempt(busy, error, async move { chat::refresh_members(&id).await });
    }
    let add = {
        let id = id.clone();
        move || nav::push(Route::PickFriends(Some(id.to_string())))
    };
    let leave = {
        let id = id.clone();
        move || remove(id.clone(), session::user_id(), "Rời nhóm này?", "Rời nhóm", status)
    };
    let invite = id.clone();
    let leads = computed(move || of.with(|of| of.as_ref().is_some_and(Conversation::leads)));
    let (count, list, row, rules, end) = (id.clone(), id.clone(), id.clone(), id.clone(), id.clone());
    let (slow, log) = (id.clone(), id.clone());
    view()
        .gap_3()
        .child(ui::error_line(error))
        .child(ui::card().p_4().child(about(id, &conversation, of, status)))
        .child(settings)
        .child(ui::section(move || format!("Thành viên ({})", chat::members(&count).len())))
        .child(ui::card().px_4().py_2().child(each(
            move || {
                let mut members = chat::members(&list);
                members.sort_by_key(|member| (!member.is_owner, !member.is_admin));
                members
            },
            |member: &Member| {
                (member.profile.id.clone(), member.is_owner, member.is_admin, member.rights, member.tag.clone())
            },
            move |member, _| member_row(row.clone(), member.get_untracked(), of, status),
        ))
        .child(when(can_add, move || {
            let id = invite.clone();
            view()
                .flex_row()
                .justify_center()
                .gap_3()
                .py_1()
                .child(ui::text_button("Thêm người", add.clone()))
                .child(ui::text_button("Link mời", move || nav::push(Route::Invite(id.to_string()))))
        })))
        .child(when(is_owner, move || rule_switches(rules.clone(), of, status)))
        .child(when(leads, move || slow_mode(slow.clone(), status)))
        .child(view().items_center().child(ui::text_button("Nhật ký nhóm", move || {
            nav::push(Route::GroupLog(log.to_string()));
        })))
        .child(ui::danger_button("Rời nhóm", || true, leave))
        .child(when(is_owner, move || {
            let id = end.clone();
            ui::danger_button("Giải tán nhóm", move || !busy.get(), move || dissolve(id.clone(), of, status))
        }))
}

/// The picture, name and description, to change for those who may.
fn about(
    id: SharedString,
    conversation: &Conversation,
    of: Memo<Option<Conversation>>,
    status: Status,
) -> impl IntoElement {
    let Status { busy, error } = status;
    let name = signal(conversation.title.clone());
    let description = signal(conversation.description.clone());
    let can_edit = computed(move || of.with(|of| of.as_ref().is_some_and(Conversation::can_edit)));
    let picture = computed(move || of.with(|of| of.as_ref().and_then(|of| of.avatar_path.clone())));
    let title = move || of.with(|of| of.as_ref().map(|of| of.title.clone()).unwrap_or_default());
    let told = move || of.with(|of| of.as_ref().map(|of| of.description.clone()).unwrap_or_default());
    let changed = move || name.with(|name| name.trim() != title()) || description.with(|text| text.trim() != told());
    let save = {
        let id = id.clone();
        move || {
            let id = id.clone();
            dismiss_keyboard();
            ui::attempt(busy, error, async move {
                let (new_name, new_text) =
                    (name.get_untracked().trim().to_owned(), description.get_untracked().trim().to_owned());
                // Only what the user changed: the rest may be newer there.
                let new_name = Some(new_name).filter(|new| *new != untracked(title));
                let new_text = Some(new_text).filter(|new| *new != untracked(told));
                let token = session::token().await?;
                db::update_group(&token, &id, new_name.as_deref(), new_text.as_deref()).await?;
                chat::refresh_conversations().await
            });
        }
    };
    let change_picture = move || {
        let (choose, clear) = (id.clone(), id.clone());
        view()
            .items_center()
            .child(ui::text_button(
                move || if picture.with(Option::is_some) { "Đổi ảnh nhóm" } else { "Chọn ảnh nhóm" },
                move || ui::attempt(busy, error, choose_picture(choose.clone(), picture)),
            ))
            .child(when(
                move || picture.with(Option::is_some),
                move || {
                    let id = clear.clone();
                    ui::text_button("Gỡ ảnh", move || {
                        let id = id.clone();
                        ui::attempt(busy, error, async move { set_picture(&id, picture, None).await });
                    })
                },
            ))
    };
    view()
        .gap_3()
        .child(view().items_center().child(ui::disc(title, picture, 96.0, || true)).child(when(can_edit, change_picture)))
        .child(
            when(can_edit, move || {
                view()
                    .gap_3()
                    .child(ui::field("Tên nhóm", name).max_length(60_u32))
                    .child(ui::field("Mô tả nhóm", description).max_length(300_u32))
                    .child(ui::primary_button(
                        "Lưu",
                        move || !busy.get() && changed() && name.with(|name| !name.trim().is_empty()),
                        save.clone(),
                    ))
            })
            .otherwise(move || {
                view()
                    .gap_1()
                    .items_center()
                    .child(
                        text(title)
                            .text_size(px(20.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_center()
                            .text_color(move || theme().foreground),
                    )
                    .child(when(move || !told().is_empty(), move || ui::hint(told).text_center()))
            }),
        )
}

async fn choose_picture(id: SharedString, old: Memo<Option<String>>) -> Result<(), ApiError> {
    let mut request = PickRequest::new(false, 1);
    request.max_dimension = Some(DevicePixels(PICTURE_SIZE));
    request.quality = Some(percentage(0.8));
    match pick_images(request).await.into_iter().next() {
        Some(file) => set_picture(&id, old, Some(file)).await,
        None => Ok(()),
    }
}

/// Shows a new picture of the group, or none, and deletes the old one.
async fn set_picture(
    id: &str,
    shown: Memo<Option<String>>,
    file: Option<PickedFile>,
) -> Result<(), ApiError> {
    let token = session::token().await?;
    let old = shown.get_untracked();
    let new = match file {
        Some(file) => {
            let path = format!("{id}/{}", uuid::Uuid::new_v4());
            let bytes = file.data.bytes().to_vec();
            storage::upload(&token, Bucket::Avatars, &path, &file.mime, bytes).await?;
            Some(path)
        }
        None => None,
    };
    db::set_group_picture(&token, id, new.as_deref()).await?;
    delete_picture(&token, old).await;
    chat::refresh_conversations().await
}

async fn delete_picture(token: &str, path: Option<String>) {
    if let Some(path) = path
        && let Err(error) = storage::delete(token, Bucket::Avatars, &[path]).await
    {
        log::warn!("the old picture of a group stays: {error:?}");
    }
}

fn rule_switches(id: SharedString, of: Memo<Option<Conversation>>, status: Status) -> impl IntoElement {
    let rule = |label: &'static str, has: fn(&Rules) -> bool, set: fn(&mut Rules, bool)| {
        let id = id.clone();
        ui::switch_row(
            label,
            move || of.with(|of| of.as_ref().is_some_and(|of| has(&of.rules))),
            move |on| {
                let Some(mut rules) = of.with_untracked(|of| of.as_ref().map(|of| of.rules)) else {
                    return;
                };
                set(&mut rules, on);
                let id = id.clone();
                ui::attempt(status.busy, status.error, async move {
                    db::set_group_rules(&session::token().await?, &id, rules).await?;
                    chat::refresh_conversations().await
                });
            },
        )
    };
    view().gap_2().child(ui::section("Thành viên được phép")).child(
        ui::card()
            .px_4()
            .py_1()
            .child(rule("Thêm người", |rules| rules.members_add, |rules, on| rules.members_add = on))
            .child(rule("Nhắn tin", |rules| rules.members_write, |rules, on| rules.members_write = on))
            .child(rule("Sửa thông tin, ghim tin", |rules| rules.members_edit, |rules, on| rules.members_edit = on)),
    )
    .child(ui::hint("Muốn khác cho một người, bấm Quản lý cạnh tên người đó."))
}

/// Each choice, in seconds: the database knows no others.
const PACES: [(u32, &str); 7] = [
    (0, "Tắt"),
    (10, "10 giây"),
    (30, "30 giây"),
    (60, "1 phút"),
    (300, "5 phút"),
    (900, "15 phút"),
    (3600, "1 giờ"),
];

/// How long ordinary members wait between two messages.
fn slow_mode(id: SharedString, status: Status) -> impl IntoElement {
    let now = {
        let id = id.clone();
        computed(move || chat::slow_seconds(&id))
    };
    let choices = PACES.map(|(seconds, label)| {
        let id = id.clone();
        ui::chip(label, move || now.get() == seconds, move || {
            let id = id.clone();
            ui::attempt(status.busy, status.error, async move {
                db::set_slow_mode(&session::token().await?, &id, seconds).await?;
                chat::refresh_members(&id).await
            });
        })
    });
    view()
        .gap_2()
        .child(ui::section("Chế độ chậm"))
        .child(view().flex_row().flex_wrap().gap_2().children(choices))
        .child(ui::hint("Mỗi thành viên phải chờ chừng ấy giữa hai tin. Trưởng nhóm và phó nhóm không phải chờ."))
}

/// What an ordinary member may do unlike the others; empty: nothing.
fn exceptions(rights: Rights, rules: Rules) -> String {
    let (add, edit) = (rights.add(rules), rights.edit(rules));
    let mut told = Vec::new();
    if add != rules.members_add {
        told.push(if add { "Được thêm người" } else { "Không được thêm người" });
    }
    if edit != rules.members_edit {
        told.push(if edit { "Được sửa nhóm" } else { "Không được sửa nhóm" });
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
        (true, ..) => Some("trưởng nhóm"),
        (_, true, _) => Some("phó nhóm"),
        (.., true) => Some("bạn"),
        _ => None,
    };
    let row = ui::person_row(&member.profile, note);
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
            ui::pill_button("Quản lý", false, move || {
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
                .action("add", if add { "Không cho thêm người" } else { "Cho thêm người" })
                .action("edit", if edit { "Không cho sửa nhóm" } else { "Cho sửa nhóm" });
        }
        menu = menu
            .action("admin", if admin { "Thôi làm phó nhóm" } else { "Chọn làm phó nhóm" })
            .action("transfer", "Chuyển quyền trưởng nhóm");
    }
    menu = menu.action("tag", if member.tag.is_some() { "Sửa nhãn" } else { "Đặt nhãn" });
    let Ok(answer) = menu.destructive("remove", "Xóa khỏi nhóm").cancel("cancel", "Hủy").show().await else {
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
            if !ui::confirm(&format!("Chuyển quyền trưởng nhóm cho {name}? Bạn sẽ là phó nhóm."), "Chuyển").await {
                return Ok(());
            }
            db::transfer_group(&session::token().await?, &group, &user).await?;
            chat::refresh_members(&group).await?;
            chat::refresh_conversations().await
        }),
        Some("tag") => nav::push(Route::MemberTag(group.to_string(), user)),
        Some("remove") => remove(group, user, "Xóa người này khỏi nhóm?", "Xóa", status),
        _ => {}
    }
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

fn dissolve(id: SharedString, of: Memo<Option<Conversation>>, Status { busy, error }: Status) {
    ui::attempt(busy, error, async move {
        let question = "Giải tán nhóm? Mọi tin nhắn sẽ bị xóa với tất cả mọi người, không lấy lại được.";
        if !ui::confirm(question, "Giải tán").await {
            return Ok(());
        }
        let token = session::token().await?;
        // First: afterwards nobody may delete it.
        delete_picture(&token, of.with_untracked(|of| of.as_ref().and_then(|of| of.avatar_path.clone()))).await;
        db::dissolve_group(&token, &id).await?;
        // Closes this page.
        chat::refresh_conversations().await
    });
}
