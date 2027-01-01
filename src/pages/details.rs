//! About a conversation: a group, or the other person.

mod group;
mod members;

use nsh_base::{alert_dialog, button, theme};
use nsh_core::{element::NavPage, prelude::*};

use super::{clear, room::attachment::bytes};
use crate::{
    chat, export, icons,
    language,
    look::Look,
    nav::{self, Route},
    people::{self, Change},
    quiet, report, secret, session, sounds,
    supabase::db::{self, Conversation, FilesOfKind, Kind, Relation},
    ui, wallpaper,
};

pub(crate) use members::members;

#[derive(Clone, Copy)]
struct Status {
    busy: Signal<bool>,
    error: Signal<Option<&'static str>>,
}

pub(crate) fn details(conversation: String) -> NavPage {
    let status = Status { busy: signal(false), error: signal(None) };
    let page = ui::titled_page(tr!("Chi tiết"));
    let Some(of) = untracked(|| chat::conversation(&conversation)) else {
        return page;
    };
    let settings = settings(conversation, status);
    page.child(ui::grouped_body(if of.is_group {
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
    let timer = timer_row(id.clone(), Status { busy, error });
    let look = look_row(id.clone());
    let paper = wallpaper_row(id.clone());
    let sounds = sounds_row(id.clone());
    let is_secret = untracked(|| secret::is(&id));
    let export = export::AVAILABLE.then(|| export_row(id.clone(), Status { busy, error }));
    let is_saved = untracked(|| chat::conversation(&id)).is_some_and(|c| c.is_saved);
    // The server cannot look into a secret chat: neither for words nor for files.
    let (files, search) = if is_secret {
        (None, None)
    } else {
        let files = view().gap_2().child(ui::section(tr!("File đã gửi"))).child(ui::card().child(sent_files(id.clone())));
        (Some(files), Some(search_row(id.clone())))
    };
    // Nobody else writes in the user's own.
    let notifies = (!is_saved).then(|| ui::switch_row(
            tr!("Thông báo tin nhắn"),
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
        ));
    view()
        .gap_2()
        .child(ui::section(tr!("Thiết lập tin nhắn")))
        .child(
            ui::card()
                .px_4()
                .py_1()
                .child(notifies)
                .child(when(
                    move || muted.with(Option::is_some),
                    move || {
                        ui::hint(move || muted.get().map(|until| quiet::label(until.as_deref())).unwrap_or_default())
                    },
                ))
                .child((sounds::AVAILABLE && !is_saved).then_some(sounds))
                .child(look)
                .child(paper)
                .child(timer)
                .child(search)
                .child(export),
        )
        .child(files)
}

fn search_row(id: String) -> impl IntoElement {
    button()
        .on_press(move || nav::push(Route::Search(id.clone())))
        .flex_row()
        .items_center()
        .gap_3()
        .py_3()
        .active(|s| s.opacity(0.6))
        .child(ui::icon(icons::MAGNIFYING_GLASS, 22.0).text_color(move || theme().muted_foreground))
        .child(
            text(tr!("Tìm trong cuộc trò chuyện"))
                .flex_1()
                .text_size(px(16.0))
                .text_color(move || theme().card_foreground),
        )
        .child(ui::icon(icons::CARET_RIGHT, 16.0).text_color(move || theme().muted_foreground))
}

/// The code of a secret chat.
fn safety_row(id: String) -> impl IntoElement {
    let asked = id.clone();
    ui::setting(
        icons::SHIELD_CHECK_FILL,
        ui::tile::GREEN,
        tr!("Mã an toàn"),
        move || if secret::compared(&asked) { tr!("Đã so với người kia") } else { tr!("Chưa so với người kia") }.to_owned(),
        move || nav::push(Route::SafetyCode(id.clone())),
    )
}

/// The colors of the conversation; pressing it shows them all.
fn look_row(id: String) -> impl IntoElement {
    let asked = id.clone();
    let of = computed(move || chat::conversation(&asked));
    let allowed = computed(move || of.with(|of| of.as_ref().is_some_and(Conversation::can_set_up)));
    let now = move || of.with(|of| Look::of(of.as_ref().and_then(|of| of.theme.as_deref())));
    button()
        .disabled(move || !allowed.get())
        .accessibility_label(move || Some(SharedString::from(tr!("Chủ đề: {0}", tr!(now().label)))))
        .on_press(move || nav::push(Route::Look(id.clone())))
        .flex_row()
        .items_center()
        .gap_3()
        .py_3()
        .active(|s| s.opacity(0.6))
        .child(ui::icon(icons::PALETTE, 22.0).text_color(move || theme().muted_foreground))
        .child(text(tr!("Chủ đề")).flex_1().text_size(px(16.0)).text_color(move || theme().foreground))
        .child(ui::hint(move || tr!(now().label)))
        .child(
            view()
                .size(px(20.0))
                .rounded(px(10.0))
                .bg_linear_to_br()
                .gradient_from(move || now().from())
                .gradient_to(move || now().to()),
        )
}

/// What the user sees behind the messages; pressing it lets them change it.
fn wallpaper_row(id: String) -> impl IntoElement {
    let asked = id.clone();
    let now = computed(move || wallpaper::of(&asked).label());
    button()
        .accessibility_label(move || Some(SharedString::from(tr!("Hình nền: {0}", now.get()))))
        .on_press(move || nav::push(Route::Wallpaper(id.clone())))
        .flex_row()
        .items_center()
        .gap_3()
        .py_3()
        .active(|s| s.opacity(0.6))
        .child(ui::icon(icons::IMAGE_SQUARE, 22.0).text_color(move || theme().muted_foreground))
        .child(text(tr!("Hình nền")).flex_1().text_size(px(16.0)).text_color(move || theme().foreground))
        .child(ui::hint(move || now.get()))
        .child(ui::icon(icons::CARET_RIGHT, 16.0).text_color(move || theme().muted_foreground))
}

/// What the conversation sounds like on this device; pressing it lets the user
/// change it.
fn sounds_row(id: String) -> impl IntoElement {
    let asked = id.clone();
    let apart = computed(move || {
        [sounds::Kind::Messages, sounds::Kind::Calls].iter().any(|kind| sounds::chosen(*kind, Some(&asked)).is_some())
    });
    let now = move || if apart.get() { tr!("Riêng") } else { tr!("Theo cài đặt chung") };
    button()
        .accessibility_label(move || Some(SharedString::from(tr!("Âm thanh: {0}", now()))))
        .on_press(move || nav::push(Route::Sounds(Some(id.clone()))))
        .flex_row()
        .items_center()
        .gap_3()
        .py_3()
        .active(|s| s.opacity(0.6))
        .child(ui::icon(icons::SPEAKER_HIGH_FILL, 22.0).text_color(move || theme().muted_foreground))
        .child(text(tr!("Âm thanh")).flex_1().text_size(px(16.0)).text_color(move || theme().foreground))
        .child(ui::hint(now))
        .child(ui::icon(icons::CARET_RIGHT, 16.0).text_color(move || theme().muted_foreground))
}

/// Saves the messages as a file.
fn export_row(id: String, Status { busy, error }: Status) -> impl IntoElement {
    let (working, so_far) = (signal(false), signal(0_usize));
    let start = move || {
        let id = id.clone();
        ui::attempt(busy, error, async move {
            let question = tr!("Lưu các tin nhắn thành file chữ trong mục Tải xuống? File không được mã hóa: ai mở được máy này đều đọc được.");
            if !ui::confirm(question, tr!("Lưu")).await {
                return Ok(());
            }
            batch(|| {
                working.set(true);
                so_far.set(0);
            });
            let saved = export::save(&id, so_far).await;
            let _ = working.try_set(false);
            let (title, told) = match saved? {
                Some(name) => (tr!("Đã lưu vào Tải xuống"), name),
                None => (tr!("Máy này không lưu được"), tr!("Cần Android 10 trở lên và còn chỗ trống.").to_owned()),
            };
            let _ = alert_dialog().title(title).description(told).action("ok", tr!("Đóng")).show().await;
            Ok(())
        });
    };
    button()
        .disabled(move || working.get())
        .accessibility_label(tr!("Xuất cuộc trò chuyện"))
        .on_press(start)
        .flex_row()
        .items_center()
        .gap_3()
        .py_3()
        .active(|s| s.opacity(0.6))
        .child(ui::icon(icons::DOWNLOAD_SIMPLE, 22.0).text_color(move || theme().muted_foreground))
        .child(text(tr!("Xuất cuộc trò chuyện")).flex_1().text_size(px(16.0)).text_color(move || theme().foreground))
        .child(ui::hint(move || if working.get() { tr!("{0} tin…", so_far.get()) } else { String::new() }))
}

/// After how long new messages delete themselves, and the times to choose from.
const TIMERS: [(Option<u32>, &str); 5] = [
    (None, "Tắt"),
    (Some(3600), "1 giờ"),
    (Some(86_400), "1 ngày"),
    (Some(604_800), "7 ngày"),
    (Some(2_592_000), "30 ngày"),
];

fn timer_row(id: String, Status { busy, error }: Status) -> impl IntoElement {
    let asked = id.clone();
    let of = computed(move || chat::conversation(&asked));
    let allowed = computed(move || of.with(|of| of.as_ref().is_some_and(Conversation::can_set_up)));
    let now = move || {
        let after = of.with(|of| of.as_ref().and_then(|of| of.expire_after));
        TIMERS.iter().find(|(seconds, _)| *seconds == after).map_or(tr!("Đang bật"), |(_, label)| tr!(*label))
    };
    button()
        .disabled(move || !allowed.get())
        .accessibility_label(move || Some(SharedString::from(tr!("Tin nhắn tự xóa: {0}", now()))))
        .on_press(move || {
            let id = id.clone();
            ui::attempt(busy, error, async move {
                match ask_timer().await {
                    Some(seconds) => chat::set_timer(&id, seconds).await,
                    None => Ok(()),
                }
            });
        })
        .flex_row()
        .items_center()
        .gap_3()
        .py_3()
        .active(|s| s.opacity(0.6))
        .child(ui::icon(icons::TIMER, 22.0).text_color(move || theme().muted_foreground))
        .child(text(tr!("Tin nhắn tự xóa")).flex_1().text_size(px(16.0)).text_color(move || theme().foreground))
        .child(ui::hint(now))
}

/// `None`: the user changed their mind.
async fn ask_timer() -> Option<Option<u32>> {
    let mut sheet = alert_dialog()
        .title(tr!("Tin nhắn tự xóa"))
        .description(tr!("Áp dụng cho tin gửi từ bây giờ, với mọi người trong cuộc trò chuyện."))
        .action_sheet();
    for (_, label) in TIMERS {
        sheet = sheet.action(label, tr!(label));
    }
    let answer = sheet.cancel("cancel", tr!("Hủy")).show().await.ok()?.action?;
    TIMERS.iter().find(|(_, label)| answer == *label).map(|(seconds, _)| *seconds)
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
            .px_4()
            .py_3()
            .active(|s| s.bg(move || theme().muted))
            .child(ui::icon(icon, 22.0).text_color(move || theme().muted_foreground))
            .child(text(label).flex_1().text_size(px(16.0)).text_color(move || theme().foreground))
            .child(ui::hint(move || count().unwrap_or_default()))
            .child(ui::icon(icons::CARET_RIGHT, 16.0).text_color(move || theme().muted_foreground))
    };
    view()
        .child(line(icons::IMAGE, language::either("Ảnh", "Photos"), Kind::Image))
        .child(line(icons::FILE_TEXT, language::either("File", "Files"), Kind::File))
        .child(line(icons::MICROPHONE, tr!("Tin thoại"), Kind::Voice))
}

/// What the user calls the other person, which only they see.
fn nickname(peer: String, Status { busy, error }: Status) -> impl IntoElement {
    let known = {
        let peer = peer.clone();
        computed(move || people::nickname(&peer).unwrap_or_default())
    };
    let name = signal(known.get_untracked());
    let changed = move || name.with(|name| name.trim() != known.get());
    // The button goes as soon as the name is known; the work goes on.
    let page = Owner::current();
    let save = move || {
        let peer = peer.clone();
        dismiss_keyboard();
        page.run(|| {
            ui::attempt(busy, error, async move {
                people::set_nickname(&peer, &name.get_untracked()).await?;
                chat::refresh_conversations().await
            });
        });
    };
    view()
        .gap_1()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(ui::field(tr!("Biệt danh"), name).max_length(50_u32).flex_1())
                .child(when(changed, move || ui::text_button(tr!("Lưu biệt danh"), save.clone()))),
        )
        .child(ui::hint(tr!("Chỉ bạn thấy tên này. Để trống để dùng lại tên của họ.")))
}

fn direct(of: Conversation, settings: View, Status { busy, error }: Status) -> View {
    let can_clear = clear::can_clear(&of);
    let safety = untracked(|| secret::is(&of.id)).then(|| ui::card().child(safety_row(of.id.clone())));
    let (id, title) = (of.id, of.title);
    // Not of what the user wrote to themselves.
    let settings = if can_clear {
        settings.gap_3().child(clear::actions(id.clone(), busy, error))
    } else {
        settings
    };
    let name = move || chat::conversation(&id).map_or_else(|| title.clone(), |of| of.title);
    let is_saved = of.is_saved;
    let asked = of.peer_id.clone();
    let (face, seen) = (asked.clone(), asked);
    let shown = name.clone();
    let seen = computed(move || seen.as_ref().map(|peer| people::last_seen(peer)).unwrap_or_default());
    let content = view()
        .gap_3()
        .child(
            view()
                .items_center()
                .gap_1()
                .child((!is_saved).then(|| ui::small_avatar(shown, move || face.clone(), 96.0)))
                .child(
                    text(name)
                        .pt_2()
                        .text_size(px(22.0))
                        .font_weight(FontWeight::BOLD)
                        .text_center()
                        .text_color(move || theme().foreground),
                )
                .child(when(move || seen.with(|seen| !seen.is_empty()), move || ui::hint(move || seen.get()))),
        )
        .child(ui::error_line(error))
        .child(safety);
    // Their account may be gone.
    let Some(peer) = of.peer_id else {
        return content.child(settings);
    };
    let relation = {
        let peer = peer.clone();
        computed(move || people::relation(&peer))
    };
    let page = {
        let peer = peer.clone();
        ui::card().child(ui::setting(
            icons::USER_CIRCLE_FILL,
            ui::tile::VIOLET,
            tr!("Trang cá nhân"),
            || tr!("Bài đăng của người này").to_owned(),
            move || nav::push(Route::Wall(peer.clone())),
        ))
    };
    let content = content.child(page).child(ui::card().p_4().child(nickname(peer.clone(), Status { busy, error }))).child(settings);
    content.child(ui::section(tr!("Bạn bè"))).child(ui::card().px_2().py_1().items_start().child(dynamic(move || {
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
            change(tr!("Chặn"), Some(tr!("Chặn người này? Hai bạn sẽ không nhắn tin được.")), Change::Block)
        };
        let report = || {
            let peer = peer.clone();
            ui::text_button(tr!("Báo cáo"), move || {
                let peer = peer.clone();
                ui::attempt(busy, error, async move { report::ask(&peer, None).await });
            })
        };
        match relation.get() {
            None => view().child(change(tr!("Kết bạn"), None, Change::Add)).child(block()),
            Some(Relation::Friend) => view()
                .child(change(tr!("Xóa bạn"), Some(tr!("Xóa người này khỏi bạn bè?")), Change::Remove))
                .child(block()),
            Some(Relation::Incoming) => {
                view().child(change(tr!("Đồng ý kết bạn"), None, Change::Add)).child(block())
            }
            Some(Relation::Outgoing) => {
                view().child(change(tr!("Hủy lời mời"), None, Change::Remove)).child(block())
            }
            Some(Relation::Blocked) => view().child(change(tr!("Bỏ chặn"), None, Change::Unblock)),
        }
        .child(report())
        .into_element()
    })))
}
