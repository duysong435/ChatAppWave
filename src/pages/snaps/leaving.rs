//! Over every page: the snaps on their way, which can be taken back, and those
//! that could not be sent.

use nsh_base::theme;
use nsh_core::prelude::*;

use super::take::whom;
use crate::{
    icons,
    media::{self, File},
    nav::{self, Route},
    session,
    snaps::leaving::{self, Leaving, Stage},
    ui,
};

/// Under the header, whose buttons stay free.
const TOP: f32 = 60.0;

pub(crate) fn leaving_snaps() -> impl IntoElement {
    view()
        .absolute()
        .left(px(12.0))
        .right(px(12.0))
        .style_with(|s| s.top(px(safe_area().top.0 + TOP)))
        .gap_2()
        .child(each(leaving::all, |one: &Leaving| one.picture.id.clone(), |one, _| line(one.get_untracked())))
}

fn line(one: Leaving) -> impl IntoElement {
    let id = one.picture.id.clone();
    let stage = {
        let id = id.clone();
        computed(move || leaving::all().into_iter().find(|one| one.picture.id == id).map(|one| one.stage))
    };
    let to = one.to.clone().unwrap_or_default();
    let words = move || match stage.get() {
        Some(Stage::Waits) => tr!("Gửi cho {0}", whom(&to)),
        Some(Stage::Offline) => tr!("Chưa gửi được. Ảnh tự gửi lại khi có mạng.").to_owned(),
        Some(Stage::Failed(problem)) => problem.to_owned(),
        _ => tr!("Đang gửi ảnh nhanh…").to_owned(),
    };
    let file = one.picture.file(&untracked(session::user_id));
    view()
        .flex_row()
        .items_center()
        .gap_3()
        .p_2()
        .rounded(px(22.0))
        .bg(move || theme().card)
        .shadow_lg()
        .child(
            view().size(px(44.0)).rounded(px(14.0)).overflow_hidden().bg(move || theme().muted).child(
                image(move || match media::file(&file) {
                    File::Here(path) => path,
                    _ => String::new(),
                })
                .object_fit(ResizeMode::Cover)
                .w_full()
                .h_full(),
            ),
        )
        .child(text(words).flex_1().number_of_lines(3).text_size(px(15.0)).text_color(move || theme().card_foreground))
        .child(dynamic(move || {
            let (id, other) = (id.clone(), id.clone());
            match stage.get() {
                Some(Stage::Waits) => ui::text_button(tr!("Hoàn tác"), move || {
                    if leaving::take_back(&id) {
                        nav::show(Route::TakeSnap);
                    }
                })
                .into_element(),
                Some(Stage::Failed(_)) => view()
                    .flex_row()
                    .items_center()
                    .child(ui::text_button(tr!("Thử lại"), move || leaving::try_again(&id)))
                    .child(ui::icon_button(icons::X, tr!("Bỏ ảnh này"), move || leaving::give_up(&other)))
                    .into_element(),
                Some(Stage::Offline) => {
                    ui::icon_button(icons::X, tr!("Bỏ ảnh này"), move || leaving::give_up(&id)).into_element()
                }
                _ => view().into_element(),
            }
        }))
}
