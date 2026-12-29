//! A person's code to scan: the user's own, and the page that one leads to.

use nsh_base::theme;
use nsh_core::{element::NavPage, prelude::*};

use super::{Actions, buttons};
use crate::{
    invite,
    pages::{account::me, invite::code},
    people, session, share,
    supabase::db::{self, Profile},
    ui,
};

/// The user's own link and code.
pub(crate) fn my_code() -> NavPage {
    let error = signal(None::<&'static str>);
    ui::attempt(signal(false), error, me::refresh());
    ui::page().title("Mã QR của tôi").header(ui::header("Mã QR của tôi", true)).child(ui::grouped_body(
        view().child(ui::error_line(error)).child(dynamic(|| match me::username() {
            name if name.is_empty() => view().into_element(),
            name => {
                let link = invite::link_to_person(&name);
                let (copied, sent) = (link.clone(), link.clone());
                let done = signal(false);
                ui::card()
                    .p_4()
                    .gap_3()
                    .items_center()
                    .child(title(me::name()))
                    .child(ui::hint(format!("@{name}")))
                    .child(code(&link, "Mã QR của bạn"))
                    .child(ui::hint("Quét bằng camera của điện thoại để kết bạn với bạn.").text_center())
                    .child(
                        view()
                            .flex_row()
                            .flex_wrap()
                            .justify_center()
                            .gap_2()
                            .child(ui::pill_button("Gửi vào trò chuyện", true, move || share::receive(&sent, Vec::new())))
                            .child(ui::pill_button("Sao chép link", false, move || {
                                drop(set_clipboard_text(copied.clone()));
                                done.set(true);
                            })),
                    )
                    .child(when(done, || ui::hint("Đã sao chép.")))
                    .into_element()
            }
        })),
    ))
}

/// Who a link leads to.
pub(crate) fn person(username: String) -> NavPage {
    let error = signal(None::<&'static str>);
    let actions = Actions { busy: signal(false), error };
    // `None`: not known yet.
    let found = signal(None::<Option<Profile>>);
    ui::attempt(actions.busy, error, async move {
        let person = db::user_named(&session::token().await?, &username).await?;
        if !untracked(people::loaded) {
            people::refresh().await?;
        }
        people::learn_pictures(person.iter().map(|p| (p.id.clone(), p.avatar_path.clone())));
        let _ = found.try_set(Some(person));
        Ok(())
    });
    ui::page().title("Kết bạn").header(ui::header("Kết bạn", true)).child(ui::scroll_body(
        view().child(ui::error_line(error)).child(dynamic(move || match found.get() {
            None if error.get().is_some() => view().into_element(),
            None => ui::hint("Đang tải…").into_element(),
            Some(None) => ui::hint("Không tìm thấy người này. Có thể họ đã đổi tên người dùng.").into_element(),
            Some(Some(person)) => about(person, actions).into_element(),
        })),
    ))
}

fn about(person: Profile, actions: Actions) -> impl IntoElement {
    let Profile { id, username, display_name, .. } = person;
    let (shown, face, of) = (display_name.clone(), id.clone(), id.clone());
    let relation = computed(move || people::relation(&of));
    view()
        .gap_3()
        .items_center()
        .child(ui::small_avatar(move || shown.clone(), move || Some(face.clone()), 96.0))
        .child(title(display_name))
        .child(ui::hint(format!("@{username}")))
        .child(if id == session::user_id() {
            ui::hint("Đây là bạn.").into_element()
        } else {
            dynamic(move || {
                buttons(view().flex_row().justify_center().gap_3(), id.clone(), relation.get(), actions).into_element()
            })
            .into_element()
        })
}

fn title(name: String) -> impl IntoElement {
    text(name)
        .text_size(px(22.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_center()
        .text_color(move || theme().foreground)
}
