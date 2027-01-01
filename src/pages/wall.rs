//! A person's page: who they are, and what they posted for their friends.

mod feed;
mod head;
mod post;
mod write;

pub(crate) use feed::feed;
pub(super) use head::chat_with;
pub(crate) use post::post;
pub(crate) use write::write_post;

use nsh_base::{alert_dialog, button, theme};
use nsh_core::{element::NavPage, prelude::*};

use super::{
    account::me,
    room::words,
};
use crate::{
    about,
    chat::words::{Piece, address, pieces},
    icons,
    language,
    media::{self, File},
    nav::{self, Origin, Route},
    people,
    posts::{self, Of},
    report, session,
    supabase::{
        ApiError,
        db::{self, Relation},
        posts::{Audience, Post},
    },
    ui,
};

type Problem = Signal<Option<&'static str>>;

/// Between the pictures of a post.
const GAP: f32 = 3.0;
/// The lines of a long post on a page with others.
const LINES: u32 = 8;

pub(crate) fn wall(user: String) -> NavPage {
    let error = signal(None::<&'static str>);
    let loading = signal(false);
    let shows = signal(Shows::Posts);
    let mine = user == session::user_id();
    let load = {
        let user = user.clone();
        move || {
            let user = user.clone();
            ui::attempt(loading, error, async move {
                if !untracked(people::loaded) {
                    people::refresh().await?;
                }
                if mine {
                    me::refresh().await?;
                }
                about::refresh(&user).await?;
                posts::refresh(&Of::One(user)).await
            });
        }
    };
    load();
    let is_friend = {
        let user = user.clone();
        computed(move || people::relation(&user) == Some(Relation::Friend))
    };
    let empty = move || match (mine, is_friend.get()) {
        (true, _) => tr!("Bạn chưa đăng bài nào."),
        (_, true) => tr!("Chưa có bài đăng nào."),
        _ => tr!("Chỉ bạn bè mới xem được bài đăng của người này."),
    };
    let content = {
        let of = Of::One(user.clone());
        let posted = of.clone();
        when(
            move || shows.get() == Shows::Posts,
            move || {
                view().gap_3().child(mine.then(prompt)).child(list(posted.clone(), Place::Wall, loading, error, empty))
            },
        )
        .otherwise(move || pictures(of.clone(), loading, error))
    };
    let body = view()
        .child(head::head(user.clone(), error))
        .child(view().px_4().pt_3().child(head::facts(user)))
        .child(tabs(shows))
        .child(view().px_4().pt_3().child(content));
    ui::titled_page(tr!("Trang cá nhân")).child(ui::pulled(ui::wide_body(body), loading, load))
}

/// Where a post shows.
#[derive(Clone, Copy, PartialEq)]
enum Place {
    /// On its author's page.
    Wall,
    /// Among those of others.
    Feed,
    /// On its own page, where all of it shows.
    Alone,
}

/// Posts, and the way to older ones; `empty` says why there are none.
fn list(
    of: Of,
    place: Place,
    loading: Signal<bool>,
    error: Problem,
    empty: impl Fn() -> &'static str + Copy + 'static,
) -> impl IntoElement {
    let wall = {
        let of = of.clone();
        computed(move || posts::wall(&of))
    };
    let older = move || {
        let of = of.clone();
        ui::attempt(loading, error, async move { posts::load_more(&of).await });
    };
    view()
        .gap_3()
        .child(ui::error_line(error))
        .child(when(
            move || error.get().is_none() && wall.with(|wall| wall.as_ref().is_none_or(|wall| wall.ids.is_empty())),
            move || {
                let words = move || if loading.get() { tr!("Đang tải…") } else { empty() };
                view().items_center().p_4().child(ui::hint(words).text_center())
            },
        ))
        .child(each(
            move || wall.get().map(|wall| wall.ids).unwrap_or_default(),
            |id: &String| id.clone(),
            move |id, _| ui::card().child(shown(id.get_untracked(), error, place)),
        ))
        .child(when(
            move || wall.with(|wall| wall.as_ref().is_some_and(|wall| wall.more)),
            move || view().items_center().child(ui::text_button(tr!("Xem bài cũ hơn"), older.clone())),
        ))
}

/// What of a person's posts their page shows.
#[derive(Clone, Copy, PartialEq)]
enum Shows {
    Posts,
    Pictures,
}

fn tabs(shows: Signal<Shows>) -> impl IntoElement {
    let tab = |label: &'static str, of: Shows| {
        let chosen = move || shows.get() == of;
        button()
            .on_press(move || shows.set(of))
            .accessibility_label(move || {
                Some(if chosen() { tr!("{label}, đang chọn", label).into() } else { SharedString::from(label) })
            })
            .flex_1()
            .items_center()
            .active(|s| s.opacity(0.6))
            .child(
                text(label)
                    .py(px(11.0))
                    .text_size(px(15.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || if chosen() { theme().primary } else { theme().muted_foreground }),
            )
            .child(
                view()
                    .h(px(3.0))
                    .w(px(48.0))
                    .rounded(px(1.5))
                    .bg(move || if chosen() { theme().primary } else { theme().card }),
            )
    };
    view().mt_3().flex_row().bg(move || theme().card).child(tab(tr!("Bài đăng"), Shows::Posts)).child(tab(language::either("Ảnh", "Photos"), Shows::Pictures))
}

/// In a row of the pictures somebody posted.
const COLUMNS: usize = 3;
/// How high they are: about as wide, on a phone.
const SQUARE: f32 = 122.0;

/// The pictures of the posts, without the words.
fn pictures(of: Of, loading: Signal<bool>, error: Problem) -> impl IntoElement {
    let wall = {
        let of = of.clone();
        computed(move || posts::wall(&of))
    };
    let all = computed(move || {
        let ids = wall.get().map(|wall| wall.ids).unwrap_or_default();
        ids.iter().filter_map(|id| posts::post(id)).flat_map(|post| files(&post).into_iter().map(move |file| (file, origin(&post)))).collect::<Vec<_>>()
    });
    let older = move || {
        let of = of.clone();
        ui::attempt(loading, error, async move { posts::load_more(&of).await });
    };
    view()
        .gap_3()
        .child(ui::error_line(error))
        .child(when(
            move || error.get().is_none() && all.with(Vec::is_empty),
            move || {
                let words = move || if loading.get() { tr!("Đang tải…") } else { tr!("Chưa có ảnh nào.") };
                view().items_center().p_4().child(ui::hint(words).text_center())
            },
        ))
        .child(dynamic(move || {
            let row = |line: &[(db::Attachment, Origin)]| {
                let tiles = line.iter().map(|(picture, from)| tile(picture.clone(), from.clone()).h(px(SQUARE)).into_element());
                let gaps = (line.len()..COLUMNS).map(|_| view().flex_1().into_element());
                view().flex_row().gap(px(GAP)).children(tiles.chain(gaps).collect::<Vec<_>>()).into_element()
            };
            all.with(|all| {
                let rows = all.chunks(COLUMNS).map(row).collect::<Vec<_>>();
                view().rounded(px(16.0)).overflow_hidden().gap(px(GAP)).children(rows).into_element()
            })
        }))
        .child(when(
            move || wall.with(|wall| wall.as_ref().is_some_and(|wall| wall.more)),
            move || view().items_center().child(ui::text_button(tr!("Xem ảnh cũ hơn"), older.clone())),
        ))
}

fn origin(post: &Post) -> Origin {
    Origin {
        conversation: None,
        user: post.author_id.clone(),
        name: name_of(&post.author_id),
        at: post.created_at.clone(),
    }
}

fn files(post: &Post) -> Vec<db::Attachment> {
    post.pictures.iter().map(|picture| picture.file(&post.author_id)).collect()
}

/// The way to a new post.
fn prompt() -> impl IntoElement {
    ui::card().child(
        button()
            .on_press(|| nav::push(Route::WritePost(None)))
            .accessibility_label(tr!("Đăng bài"))
            .flex_row()
            .items_center()
            .gap_3()
            .p_3()
            .active(|s| s.bg(move || theme().muted))
            .child(ui::small_avatar(me::name, || Some(session::user_id()), 40.0))
            .child(ui::hint(tr!("Bạn đang nghĩ gì?")).flex_1().text_size(px(16.0)))
            .child(ui::icon(icons::IMAGE, 24.0).text_color(move || theme().primary)),
    )
}

fn shown(id: String, error: Problem, place: Place) -> View {
    let alone = place == Place::Alone;
    let of = {
        let id = id.clone();
        computed(move || posts::post(&id))
    };
    let words = computed(move || of.with(|of| of.as_ref().map(|of| of.body.clone()).unwrap_or_default()));
    let pictures = computed(move || of.with(|of| of.as_ref().map(|of| (files(of), origin(of)))));
    let open = {
        let id = id.clone();
        move || nav::push(Route::Post(id.clone()))
    };
    let said = when(
        move || words.with(|words| !words.is_empty()),
        move || {
            let whole = view().px_4().pb_3().child(linked(words, (!alone).then_some(LINES), error));
            if alone { whole } else { whole.on_press(open.clone()) }
        },
    );
    view()
        .child(top(of, error, place))
        .child(said)
        .child(dynamic(move || match pictures.get() {
            Some((pictures, from)) => grid(&pictures, &from).into_element(),
            None => view().into_element(),
        }))
        .child(bottom(id, of, error, alone))
}

/// Who posted it, when and for whom, and what can be done with it.
fn top(of: Memo<Option<Post>>, error: Problem, place: Place) -> impl IntoElement {
    let author = of.with_untracked(|of| of.as_ref().map(|of| of.author_id.clone())).unwrap_or_default();
    let name = {
        let author = author.clone();
        move || name_of(&author)
    };
    let when_and_whom = move || {
        of.with(|of| {
            of.as_ref().map_or_else(String::new, |of| {
                let edited = if of.edited_at.is_some() { tr!(" · Đã sửa") } else { "" };
                let whom = match of.audience {
                    Audience::Friends => tr!("Bạn bè"),
                    Audience::Me => tr!("Chỉ mình tôi"),
                };
                format!("{}{edited} · {whom}", ui::moment(&of.created_at))
            })
        })
    };
    let busy = signal(false);
    // The post may go before the work with it ends.
    let page = Owner::current();
    view()
        .flex_row()
        .items_center()
        .gap_3()
        .pl_4()
        .pr_1()
        .py_2()
        .child(who(name.clone(), author, place).child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    text(name)
                        .number_of_lines(1)
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().card_foreground),
                )
                .child(ui::hint(when_and_whom).number_of_lines(1)),
        ))
        .child(ui::icon_button(icons::DOTS_THREE, tr!("Tùy chọn bài đăng"), move || {
            if let Some(post) = of.get_untracked() {
                page.run(|| ui::attempt(busy, error, choose(post)));
            }
        }))
}

/// The author's face, and beside it what is added; away from their page, it
/// leads there.
fn who(name: impl Fn() -> String + Clone + 'static, author: String, place: Place) -> View {
    let face = author.clone();
    let line = view().flex_1().min_w(px(0.0)).flex_row().items_center().gap_3();
    let line = if place == Place::Wall {
        line
    } else {
        let name = name.clone();
        line.label(move || SharedString::from(tr!("Trang của {0}", name())))
            .active(|s| s.opacity(0.6))
            .on_press(move || nav::push(Route::Wall(author.clone())))
    };
    line.child(ui::small_avatar(name, move || Some(face.clone()), 40.0))
}

/// What the user calls the author of a post here: themselves or a friend.
pub(super) fn name_of(user: &str) -> String {
    if user == session::user_id() {
        return me::name();
    }
    let known = || people::all(Relation::Friend).into_iter().find(|p| p.profile.id == user);
    people::nickname(user).or_else(|| known().map(|p| p.profile.display_name)).unwrap_or_default()
}

async fn choose(post: Post) -> Result<(), ApiError> {
    let mine = post.author_id == session::user_id();
    let sheet = alert_dialog().title(tr!("Bài đăng")).action_sheet();
    let sheet = if mine {
        sheet.action("edit", tr!("Sửa bài đăng")).destructive("delete", tr!("Xóa bài đăng"))
    } else {
        sheet.action("report", tr!("Báo cáo bài đăng"))
    };
    let answer = sheet.cancel("cancel", tr!("Hủy")).show().await.ok().and_then(|answer| answer.action);
    match answer.as_deref() {
        Some("edit") => nav::push(Route::WritePost(Some(post.id))),
        Some("delete") if ui::confirm(tr!("Xóa bài đăng này? Ảnh, lượt thích và bình luận cũng mất."), tr!("Xóa")).await => {
            posts::delete(&post).await?;
            nav::close(&Route::Post(post.id));
        }
        Some("report") => report::ask_post(&post.author_id, &post.id, tr!("Báo cáo bài đăng này vì")).await?,
        _ => {}
    }
    Ok(())
}

/// How many like it and what was said, and the user's own part in it.
fn bottom(id: String, of: Memo<Option<Post>>, error: Problem, alone: bool) -> impl IntoElement {
    let liked = computed(move || of.with(|of| of.as_ref().is_some_and(|of| of.liked)));
    let likes = move || of.with(|of| of.as_ref().map_or(0, |of| of.likes));
    let comments = move || of.with(|of| of.as_ref().map_or(0, |of| of.comments));
    let busy = signal(false);
    let like = {
        let id = id.clone();
        move || {
            let (id, liked) = (id.clone(), !liked.get_untracked());
            ui::attempt(busy, error, async move { posts::like(&id, liked).await });
        }
    };
    let color = move || if liked.get() { theme().destructive } else { theme().muted_foreground };
    let part = || {
        button().flex_row().items_center().gap_2().min_h(px(44.0)).px_3().rounded(px(12.0)).active(|s| s.opacity(0.6))
    };
    let number = |count: i64| if count == 0 { String::new() } else { count.to_string() };
    view()
        .flex_row()
        .items_center()
        .px_1()
        .py_1()
        .child(
            part()
                .on_press(like)
                .accessibility_label(move || {
                    let what = if liked.get() { tr!("Bỏ thích") } else { tr!("Thích") };
                    Some(SharedString::from(tr!("{what}, {0} lượt thích", likes(), what)))
                })
                .child(
                    ui::changing_icon(move || if liked.get() { icons::HEART_FILL } else { icons::HEART }, 23.0)
                        .text_color(color),
                )
                .child(text(move || number(likes())).text_size(px(15.0)).text_color(color)),
        )
        .child((!alone).then(|| {
            part()
                .on_press(move || nav::push(Route::Post(id.clone())))
                .accessibility_label(move || Some(SharedString::from(tr!("Bình luận, {0}", comments()))))
                .child(ui::icon(icons::CHAT_CIRCLE, 23.0).text_color(move || theme().muted_foreground))
                .child(
                    text(move || number(comments())).text_size(px(15.0)).text_color(move || theme().muted_foreground),
                )
        }))
}

/// Words with links that open; at most this many lines of them.
fn linked(words: Memo<String>, most: Option<u32>, error: Problem) -> impl IntoElement {
    dynamic(move || {
        let color = move || theme().card_foreground;
        let mut all = text("").text_size(px(16.0)).text_color(color);
        if let Some(most) = most {
            all = all.number_of_lines(most);
        }
        for part in words.with(|words| pieces(words, &[])) {
            all = all.child(match part {
                Piece::Plain(words) | Piece::Name(words) => text(words),
                Piece::Link(link) => {
                    let leads_to = address(&link);
                    text(link).underline().on_press(move || words::open(leads_to.clone(), error))
                }
            });
        }
        all.into_element()
    })
}

/// The pictures of a post, as wide as the post, in lines. All of every picture
/// shows: a line is as high as its pictures need side by side.
fn grid(pictures: &[db::Attachment], from_whom: &Origin) -> impl IntoElement {
    let ratios: Vec<f32> = pictures.iter().map(ratio).collect();
    let mut from = 0;
    let rows = lines(&ratios).into_iter().map(|count| {
        let line = from..from + count;
        from = line.end;
        let tiles = line.clone().map(|at| {
            // Below 1 in all, shares would not fill the line.
            tile(pictures[at].clone(), from_whom.clone()).min_w(px(0.0)).flex_grow(ratios[at] * 100.0).into_element()
        });
        view()
            .w_full()
            .aspect_ratio(ratios[line].iter().sum::<f32>())
            .flex_row()
            .gap(px(GAP))
            .children(tiles.collect::<Vec<_>>())
            .into_element()
    });
    view().gap(px(GAP)).children(rows.collect::<Vec<_>>())
}

/// How wide a picture is for its height. One many times as long as it is wide
/// would fill page after page: that one is cut.
#[allow(clippy::cast_possible_truncation)]
fn ratio(picture: &db::Attachment) -> f32 {
    match (picture.width, picture.height) {
        (Some(width), Some(height)) if width >= 1.0 && height >= 1.0 => (width / height).clamp(0.2, 5.0) as f32,
        _ => 1.0,
    }
}

/// How many pictures of these ratios each line has: up to 3, fewer if they are
/// wide, which would leave them low.
fn lines(ratios: &[f32]) -> Vec<usize> {
    let mut lines: Vec<(usize, f32)> = Vec::new();
    for ratio in ratios {
        match lines.last_mut() {
            Some((count, wide)) if *count < 3 && *wide < 2.0 => {
                *count += 1;
                *wide += ratio;
            }
            _ => lines.push((1, *ratio)),
        }
    }
    // One narrow picture left over would be higher than all the others.
    if let [.., before, last] = lines.as_mut_slice()
        && last.1 < 0.8
    {
        before.0 += last.0;
        lines.pop();
    }
    lines.into_iter().map(|(count, _)| count).collect()
}

fn tile(picture: db::Attachment, from: Origin) -> View {
    media::want(&picture);
    let of = picture.clone();
    let file = computed(move || media::file(&of));
    view()
        .flex_1()
        .overflow_hidden()
        .items_center()
        .justify_center()
        .bg(move || theme().accent)
        .label(tr!("Ảnh"))
        .on_press(move || {
            if file.with_untracked(|file| matches!(file, File::Failed)) {
                media::want(&picture);
            } else {
                nav::push(Route::Picture(picture.clone(), from.clone()));
            }
        })
        .child(
            when(
                move || file.with(|file| matches!(file, File::Here(_))),
                move || {
                    image(move || match file.get() {
                        File::Here(path) => path,
                        _ => String::new(),
                    })
                    .absolute()
                    .inset_0()
                    .w_full()
                    .h_full()
                    .object_fit(ResizeMode::Cover)
                },
            )
            .otherwise(move || {
                ui::hint(move || if file.with(|file| matches!(file, File::Failed)) { tr!("Tải lại") } else { tr!("Đang tải…") })
            }),
        )
}

#[cfg(test)]
mod tests {
    use super::lines;

    #[test]
    fn pictures_share_lines_by_their_shape() {
        const SCREEN: f32 = 0.45;
        const WIDE: f32 = 1.78;
        assert_eq!(lines(&[]), Vec::<usize>::new());
        assert_eq!(lines(&[SCREEN]), [1]);
        assert_eq!(lines(&[SCREEN; 2]), [2]);
        assert_eq!(lines(&[SCREEN; 4]), [4]);
        assert_eq!(lines(&[SCREEN; 5]), [3, 2]);
        assert_eq!(lines(&[WIDE; 5]), [2, 2, 1]);
        assert_eq!(lines(&[1.0; 10]), [2; 5]);
    }
}
