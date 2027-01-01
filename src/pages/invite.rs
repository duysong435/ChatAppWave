//! The link to a group: showing and making it, who asks to be let in, and the
//! page it leads to.

use nsh_base::theme;
use nsh_core::{element::{ImageSrc, NavPage}, prelude::*};

use crate::{
    chat, invite,
    nav::{self, Route},
    session, share,
    supabase::{
        db::Profile,
        invites::{self, Invite, Invited},
    },
    ui,
};

const TIMES: [(Option<u32>, &str); 4] =
    [(Some(24), "1 ngày"), (Some(168), "7 ngày"), (Some(720), "30 ngày"), (None, "Không hết hạn")];
const USES: [(Option<u32>, &str); 4] =
    [(None, "Không giới hạn"), (Some(1), "1 người"), (Some(10), "10 người"), (Some(50), "50 người")];
const QR: f32 = 220.0;

#[derive(Clone, Copy)]
struct Status {
    busy: Signal<bool>,
    error: Signal<Option<&'static str>>,
}

pub(crate) fn invite(group: String) -> NavPage {
    let status = Status { busy: signal(false), error: signal(None) };
    // `None`: not known yet.
    let shown = signal(None::<Option<Invite>>);
    let requests = signal(Vec::<Profile>::new());
    let of = {
        let group = group.clone();
        computed(move || chat::conversation(&group))
    };
    let admin = computed(move || of.with(|of| of.as_ref().is_some_and(|of| of.is_owner || of.is_admin)));
    {
        let group = group.clone();
        spawn(async move {
            let found = async { invites::invite(&session::token().await?, &group).await }.await;
            match found {
                Ok(found) => drop(shown.try_set(Some(found))),
                Err(problem) => drop(status.error.try_set(Some(problem.message()))),
            }
        });
    }
    // Again whenever somebody asks, or another admin answers.
    let waiting = computed(move || of.with(|of| of.as_ref().map_or(0, |of| of.join_requests)));
    {
        let group = group.clone();
        effect(move || {
            if admin.get() && waiting.get() > 0 {
                let group = group.clone();
                spawn(async move {
                    let found = async { invites::requests(&session::token().await?, &group).await }.await;
                    match found {
                        Ok(found) => drop(requests.try_set(found)),
                        Err(problem) => drop(status.error.try_set(Some(problem.message()))),
                    }
                });
            } else {
                requests.set(Vec::new());
            }
        });
    }
    let (row, link, new) = (group.clone(), group.clone(), group);
    ui::titled_page(tr!("Link mời")).child(ui::grouped_body(
        view()
            .child(ui::error_line(status.error))
            .child(when(
                move || requests.with(|requests| !requests.is_empty()),
                move || {
                    let row = row.clone();
                    view()
                        .gap_2()
                        .child(ui::section(move || tr!("Xin vào nhóm ({0})", requests.with(Vec::len))))
                        .child(ui::card().px_4().py_2().child(each(
                            move || requests.get(),
                            |person: &Profile| person.id.clone(),
                            move |person, _| request_row(row.clone(), person.get_untracked(), requests, status),
                        )))
                },
            ))
            .child(dynamic(move || match shown.get() {
                None if status.error.get().is_some() => view().into_element(),
                None => ui::hint(tr!("Đang tải…")).into_element(),
                Some(None) => ui::hint(tr!("Nhóm chưa có link mời nào dùng được.")).into_element(),
                Some(Some(invite)) => good(link.clone(), &invite, shown, admin, status).into_element(),
            }))
            .child(when(
                move || admin.get() && shown.with(Option::is_some),
                move || new_link(new.clone(), shown, status),
            )),
    ))
}

/// The link and its code, to send or show.
fn good(
    group: String,
    invite: &Invite,
    shown: Signal<Option<Option<Invite>>>,
    admin: Memo<bool>,
    Status { busy, error }: Status,
) -> impl IntoElement {
    let link = invite::link(&invite.code);
    let (copied, sent) = (link.clone(), link.clone());
    let done = signal(false);
    let code = code(&link, tr!("Mã QR của link mời"));
    let revoke = move || {
        let group = group.clone();
        ui::attempt(busy, error, async move {
            if ui::confirm(tr!("Hủy link này? Người có link sẽ không vào nhóm được nữa."), tr!("Hủy link")).await {
                invites::revoke(&session::token().await?, &group).await?;
                let _ = shown.try_set(Some(None));
            }
            Ok(())
        });
    };
    ui::card()
        .p_4()
        .gap_3()
        .items_center()
        .child(code)
        .child(text(link).text_sm().text_center().text_color(move || theme().card_foreground))
        .child(ui::hint(told(invite)).text_center())
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .justify_center()
                .gap_2()
                .child(ui::pill_button(tr!("Gửi vào trò chuyện"), true, move || share::receive(&sent, Vec::new())))
                .child(ui::pill_button(tr!("Sao chép"), false, move || {
                    drop(set_clipboard_text(copied.clone()));
                    done.set(true);
                })),
        )
        .child(when(move || done.get(), || ui::hint(tr!("Đã sao chép."))))
        .child(when(move || admin.get(), move || ui::text_button(tr!("Hủy link"), revoke.clone())))
}

/// A link as a code to scan.
pub(super) fn code(link: &str, label: &'static str) -> Option<View> {
    invite::qr(link).map(|drawing| {
        // Dark on light whatever the theme: some scanners read nothing else.
        view().p_2().rounded(px(16.0)).bg(rgb(0x00ff_ffff)).label(label).child(
            svg(move || ImageSrc::svg_markup(&drawing)).size(px(QR)).text_color(rgb(0x0000_0000)),
        )
    })
}

/// Until when and for how many a link is good.
fn told(invite: &Invite) -> String {
    let until = match &invite.expires_at {
        Some(at) => tr!("Hết hạn {0}", ui::moment(at)),
        None => tr!("Không hết hạn").to_owned(),
    };
    let uses = match invite.max_uses {
        Some(most) => tr!("{0}/{most} người đã vào", invite.uses, most),
        None => tr!("{0} người đã vào", invite.uses),
    };
    let approval = if invite.approval { tr!(" · Phải được duyệt") } else { "" };
    format!("{until} · {uses}{approval}")
}

fn new_link(group: String, shown: Signal<Option<Option<Invite>>>, Status { busy, error }: Status) -> impl IntoElement {
    let hours = signal(Some(168_u32));
    let uses = signal(None::<u32>);
    let approval = signal(false);
    let there = move || shown.with(|shown| matches!(shown, Some(Some(_))));
    let make = move || {
        let group = group.clone();
        ui::attempt(busy, error, async move {
            if untracked(there) && !ui::confirm(tr!("Tạo link mới? Link cũ sẽ không dùng được nữa."), tr!("Tạo link")).await {
                return Ok(());
            }
            let token = session::token().await?;
            let made =
                invites::make(&token, &group, hours.get_untracked(), uses.get_untracked(), approval.get_untracked())
                    .await?;
            let _ = shown.try_set(Some(Some(made)));
            Ok(())
        });
    };
    view().gap_2().child(ui::section(tr!("Link mới"))).child(
        ui::card()
            .p_4()
            .gap_3()
            .child(ui::hint(tr!("Hết hạn sau")))
            .child(chips(&TIMES, hours))
            .child(ui::hint(tr!("Số người vào được")))
            .child(chips(&USES, uses))
            .child(ui::switch_row(tr!("Phải được duyệt mới vào"), move || approval.get(), move |on| approval.set(on)))
            .child(ui::primary_button(tr!("Tạo link"), move || !busy.get(), make)),
    )
}

fn chips(choices: &'static [(Option<u32>, &'static str)], chosen: Signal<Option<u32>>) -> impl IntoElement {
    view().flex_row().flex_wrap().gap_2().children(
        choices
            .iter()
            .map(|(value, label)| {
                ui::chip(tr!(*label), move || chosen.get() == *value, move || chosen.set(*value)).into_element()
            })
            .collect::<Vec<_>>(),
    )
}

fn request_row(
    group: String,
    person: Profile,
    requests: Signal<Vec<Profile>>,
    Status { busy, error }: Status,
) -> impl IntoElement {
    let user = person.id.clone();
    let answer = move |accept: bool| {
        let (group, user) = (group.clone(), user.clone());
        move || {
            let (group, user) = (group.clone(), user.clone());
            ui::attempt(busy, error, async move {
                invites::answer(&session::token().await?, &group, &user, accept).await?;
                chat::refresh_members(&group).await?;
                chat::refresh_conversations().await?;
                // Last: this row goes with it.
                requests.update(|requests| requests.retain(|person| person.id != user));
                Ok(())
            });
        }
    };
    ui::person_row(&person, None)
        .child(ui::pill_button(tr!("Từ chối"), false, answer(false)))
        .child(ui::pill_button(tr!("Duyệt"), true, answer(true)))
}

/// Where a link leads: what the group is, and joining it.
pub(crate) fn join(code: String) -> NavPage {
    let status = Status { busy: signal(false), error: signal(None) };
    let found = signal(None::<Invited>);
    {
        let code = code.clone();
        ui::attempt(status.busy, status.error, async move {
            let group = invites::see(&session::token().await?, &code).await?;
            let _ = found.try_set(Some(group));
            Ok(())
        });
    }
    let busy = status.busy;
    ui::titled_page(tr!("Vào nhóm")).child(ui::scroll_body(
        view()
            .child(ui::error_line(status.error))
            .child(when(
                move || busy.get() && found.with(Option::is_none),
                || ui::hint(tr!("Đang tải…")),
            ))
            .child(dynamic(move || match found.get() {
                Some(group) => about(code.clone(), group, found, status).into_element(),
                None => view().into_element(),
            })),
    ))
}

fn about(
    code: String,
    group: Invited,
    found: Signal<Option<Invited>>,
    Status { busy, error }: Status,
) -> impl IntoElement {
    let Invited { title, description, avatar_path, member_count, joined, approval, requested, .. } = group.clone();
    let name = title.clone();
    let label = match (joined, approval) {
        (true, _) => tr!("Mở nhóm"),
        (_, true) => tr!("Xin vào nhóm"),
        _ => tr!("Vào nhóm"),
    };
    let enter = move || {
        let (code, group) = (code.clone(), group.clone());
        ui::attempt(busy, error, async move {
            let answer = invites::join(&session::token().await?, &code).await?;
            if answer.joined {
                chat::refresh_conversations().await?;
                nav::replace_all(Route::Room(answer.conversation_id));
            } else {
                let _ = found.try_set(Some(Invited { requested: true, ..group }));
            }
            Ok(())
        });
    };
    view()
        .gap_3()
        .items_center()
        .child(ui::disc(move || name.clone(), computed(move || avatar_path.clone()), 96.0, || true))
        .child(
            text(title)
                .text_size(px(22.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_center()
                .text_color(move || theme().foreground),
        )
        .child(ui::hint(tr!("{member_count} thành viên", member_count)))
        .child((!description.is_empty()).then(|| ui::hint(description).text_center()))
        .child(if requested && !joined {
            ui::hint(tr!("Đã gửi yêu cầu. Nhóm sẽ hiện trong danh sách khi được duyệt.")).text_center().into_element()
        } else {
            view().w_full().child(ui::primary_button(label, move || !busy.get(), enter)).into_element()
        })
}
