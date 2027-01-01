//! A word or two about a member of a group.

use nsh_core::{element::NavPage, prelude::*};

use crate::{chat, nav, session, supabase::db, ui};

const MAX_LENGTH: u32 = 20;

pub(crate) fn member_tag(group: String, user: String) -> NavPage {
    let (busy, error) = (signal(false), signal(None::<&'static str>));
    let old = untracked(|| chat::tag_of(&group, &user)).unwrap_or_default();
    let tag = signal(old.clone());
    let name = untracked(|| chat::name_of(&user));
    let save = move || {
        dismiss_keyboard();
        let (group, user) = (group.clone(), user.clone());
        ui::attempt(busy, error, async move {
            db::set_member_tag(&session::token().await?, &group, &user, tag.get_untracked().trim()).await?;
            chat::refresh_members(&group).await?;
            nav::pop();
            Ok(())
        });
    };
    ui::titled_page(tr!("Nhãn thành viên")).child(ui::scroll_body(
        view()
            .child(ui::hint(tr!("Hiện cạnh tên của {name}, cả nhóm đều thấy. Để trống để bỏ nhãn.", name)))
            .child(ui::field(tr!("Ví dụ: Kế toán"), tag).max_length(MAX_LENGTH))
            .child(ui::error_line(error))
            .child(ui::primary_button(tr!("Lưu"), move || !busy.get() && tag.with(|tag| tag.trim() != old), save)),
    ))
}
