//! One post, and what is said of it.

use std::time::Duration;

use nsh_base::{alert_dialog, theme};
use nsh_core::{element::NavPage, prelude::*};

use super::{Place, Problem, linked, shown};
use crate::{
    icons,
    look::Look,
    nav::{self, Route},
    people, posts, report, session,
    supabase::{
        ApiError,
        posts::{self as server, Comment},
    },
    ui,
};

const MAX_LENGTH: u32 = 1000;

type Comments = Signal<Option<Vec<Comment>>>;

pub(crate) fn post(id: String) -> NavPage {
    let error = signal(None::<&'static str>);
    let busy = signal(false);
    let comments: Comments = signal(None);
    let words = signal(String::new());
    let whole = element_ref();
    // What a comment tried again is known by.
    let next = signal(uuid::Uuid::new_v4().to_string());
    let here = {
        let id = id.clone();
        computed(move || posts::post(&id).is_some())
    };
    let load = {
        let id = id.clone();
        move || {
            let id = id.clone();
            ui::attempt(busy, error, async move { refresh(&id, comments).await });
        }
    };
    if here.get_untracked() {
        load();
    }
    let send = {
        let id = id.clone();
        move || {
            dismiss_keyboard();
            let id = id.clone();
            ui::attempt(busy, error, async move {
                let body = words.get_untracked();
                server::comment(&session::token().await?, &next.get_untracked(), &id, body.trim()).await?;
                next.set(uuid::Uuid::new_v4().to_string());
                words.set(String::new());
                refresh(&id, comments).await?;
                // Once it is laid out: the new comment is the last.
                timer(Duration::from_millis(100)).await;
                whole.scroll_to_end(true);
                Ok(())
            });
        }
    };
    let look = computed(|| Look::of(None));
    let content = move || {
        let id = id.clone();
        view()
            .flex_1()
            .pb_keyboard()
            .child(ui::pulled(
                ui::grouped_body(
                    view()
                        .child(ui::card().child(shown(id.clone(), error, Place::Alone)))
                        .child(ui::error_line(error))
                        .child(said(id, comments, error, busy)),
                )
                .element_ref(&whole),
                busy,
                load.clone(),
            ))
            .child(
                view()
                    .flex_row()
                    .items_end()
                    .gap_2()
                    .px_2()
                    .pt_2()
                    .pb_safe_area_plus(px(8.0))
                    .bg(move || theme().background)
                    .child(
                        ui::field("Viết bình luận", words)
                            .multiline(true)
                            .max_length(MAX_LENGTH)
                            .max_h(px(110.0))
                            .rounded(px(23.0))
                            .flex_1(),
                    )
                    .child(ui::send_button(
                        look,
                        move || !busy.get() && words.with(|words| !words.trim().is_empty()),
                        send.clone(),
                    )),
            )
    };
    ui::page().title("Bài đăng").header(ui::header("Bài đăng", true)).child(
        view()
            .flex_1()
            .bg(move || theme().background)
            .child(when(move || here.get(), content).otherwise(|| {
                view().items_center().p_6().child(ui::hint("Bài đăng này không còn."))
            })),
    )
}

async fn refresh(id: &str, comments: Comments) -> Result<(), ApiError> {
    let found = server::comments(&session::token().await?, id).await?;
    people::learn_pictures(found.iter().map(|c| (c.author_id.clone(), c.avatar_path.clone())));
    posts::count_comments(id, found.len());
    let _ = comments.try_set(Some(found));
    Ok(())
}

fn said(post: String, comments: Comments, error: Problem, busy: Signal<bool>) -> impl IntoElement {
    let none = move || match comments.with(|c| c.as_ref().map(Vec::is_empty)) {
        None if error.get().is_none() => Some("Đang tải bình luận…"),
        Some(true) => Some("Chưa có bình luận nào."),
        _ => None,
    };
    view()
        .gap_2()
        .child(when(move || none().is_some(), move || ui::hint(move || none().unwrap_or_default())))
        .child(each(
            move || comments.get().unwrap_or_default(),
            |comment: &Comment| comment.id.clone(),
            move |comment, _| line(post.clone(), comment.get_untracked(), comments, error, busy),
        ))
}

fn line(post: String, comment: Comment, comments: Comments, error: Problem, busy: Signal<bool>) -> impl IntoElement {
    let Comment { id, body, created_at, author_id, display_name, .. } = comment;
    let name = people::nickname(&author_id).unwrap_or(display_name);
    let (face, of, opens) = (name.clone(), author_id.clone(), author_id.clone());
    let body = computed(move || body.clone());
    // The comment goes before the work with it ends.
    let page = Owner::current();
    view()
        .flex_row()
        .gap_2()
        .child(
            view()
                .label(SharedString::from(format!("Trang của {name}")))
                .on_press(move || nav::push(Route::Wall(opens.clone())))
                .child(ui::small_avatar(move || face.clone(), move || Some(of.clone()), 36.0)),
        )
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .px_3()
                .py_2()
                .rounded(px(14.0))
                .bg(move || theme().card)
                .child(
                    text(name)
                        .number_of_lines(1)
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().card_foreground),
                )
                .child(linked(body, None, error))
                .child(ui::hint(ui::moment(&created_at)).text_xs()),
        )
        .child(ui::icon_button(icons::DOTS_THREE, "Tùy chọn bình luận", move || {
            let (post, id, author) = (post.clone(), id.clone(), author_id.clone());
            page.run(|| {
                ui::attempt(busy, error, async move { choose(&post, &id, &author, comments).await });
            });
        }))
}

async fn choose(post: &str, id: &str, author: &str, comments: Comments) -> Result<(), ApiError> {
    let me = session::user_id();
    let my_post = untracked(|| posts::post(post)).is_some_and(|post| post.author_id == me);
    let mut sheet = alert_dialog().title("Bình luận").action_sheet();
    if author != me {
        sheet = sheet.action("report", "Báo cáo bình luận");
    }
    if author == me || my_post {
        sheet = sheet.destructive("delete", "Xóa bình luận");
    }
    let answer = sheet.cancel("cancel", "Hủy").show().await.ok().and_then(|answer| answer.action);
    match answer.as_deref() {
        Some("report") => report::ask_post(author, id, "Báo cáo bình luận này vì").await,
        Some("delete") => {
            match server::delete_comment(&session::token().await?, id).await {
                // Somebody else did it.
                Err(error) if error.is("CW005") => {}
                other => other?,
            }
            refresh(post, comments).await
        }
        _ => Ok(()),
    }
}
