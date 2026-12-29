//! About a conversation: a group, or the other person.

mod group;

use nsh_base::{button, theme};
use nsh_core::{element::NavPage, prelude::*};

use super::room::attachment::bytes;
use crate::{
    chat, icons,
    nav::{self, Route},
    people::{self, Change},
    quiet, session,
    supabase::db::{self, Conversation, FilesOfKind, Kind, Relation},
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
    let settings = settings(conversation, status);
    page.child(ui::scroll_body(if of.is_group {
        group::group(of, settings, status)
    } else {
        direct(of, settings, status)
    }))
}

/// What every conversation has.
fn settings(id: String, Status { busy, error }: Status) -> View {
    let muted = {
        let id = id.clone();
        computed(move || chat::conversation(&id).filter(|c| c.muted).map(|c| c.muted_until))
    };
    let search = {
        let id = id.clone();
        move || nav::push(Route::Search(id.clone()))
    };
    let files = sent_files(id.clone());
    view()
        .gap_1()
        .child(ui::section("Thiết lập tin nhắn"))
        .child(ui::switch_row(
            "Thông báo tin nhắn",
            move || muted.with(Option::is_none),
            move |on| {
                let id = id.clone();
                ui::attempt(busy, error, async move {
                    let minutes = if on { Some(Some(0)) } else { quiet::ask().await };
                    match minutes {
                        Some(minutes) => quiet::set(Some(&id), minutes).await,
                        None => Ok(()),
                    }
                });
            },
        ))
        .child(when(
            move || muted.with(Option::is_some),
            move || ui::hint(move || muted.get().map(|until| quiet::label(until.as_deref())).unwrap_or_default()),
        ))
        .child(view().items_start().child(ui::text_button("Tìm trong cuộc trò chuyện", search)))
        .child(ui::section("File đã gửi"))
        .child(files)
}

/// How many files of each kind there are; pressing one shows them.
fn sent_files(id: String) -> impl IntoElement {
    // `None` until known: the lists open without it.
    let found = signal(None::<Vec<FilesOfKind>>);
    {
        let id = id.clone();
        spawn(async move {
            let summary = match session::token().await {
                Ok(token) => db::files_summary(&token, &id).await,
                Err(error) => Err(error),
            };
            match summary {
                Ok(summary) => {
                    let _ = found.try_set(Some(summary));
                }
                Err(error) => log::warn!("the files of a conversation were not counted: {error:?}"),
            }
        });
    }
    let line = |icon: &'static str, label: &'static str, kind: Kind| {
        let id = id.clone();
        let count = move || {
            found.with(|found| {
                let found = found.as_ref()?;
                Some(match found.iter().find(|of| of.kind == kind) {
                    Some(of) => format!("{} · {}", of.files, bytes(of.bytes)),
                    None => "0".to_owned(),
                })
            })
        };
        button()
            .on_press(move || nav::push(Route::Files(id.clone(), kind)))
            .flex_row()
            .items_center()
            .gap_3()
            .px_2()
            .py_3()
            .rounded(move || theme().radius)
            .active(|s| s.bg(move || theme().muted))
            .child(ui::icon(icon, 22.0).text_color(move || theme().muted_foreground))
            .child(text(label).flex_1().text_size(px(16.0)).text_color(move || theme().foreground))
            .child(ui::hint(move || count().unwrap_or_default()))
            .child(ui::icon(icons::CARET_RIGHT, 16.0).text_color(move || theme().muted_foreground))
    };
    view()
        .child(line(icons::IMAGE, "Ảnh", Kind::Image))
        .child(line(icons::FILE_TEXT, "File", Kind::File))
        .child(line(icons::MICROPHONE, "Tin thoại", Kind::Voice))
}

fn direct(of: Conversation, settings: View, Status { busy, error }: Status) -> View {
    let content = view().child(ui::error_line(error)).child(ui::section(of.title)).child(settings);
    // Their account may be gone.
    let Some(peer) = of.peer_id else {
        return content;
    };
    let relation = {
        let peer = peer.clone();
        computed(move || people::relation(&peer))
    };
    content.child(ui::section("Bạn bè")).child(view().items_start().child(dynamic(move || {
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
