//! The composer: text, files and voice messages.

use std::{cell::Cell, rc::Rc, time::Duration};

use nsh_base::{alert_dialog, button, theme};
use nsh_core::{
    element::Selection,
    file_dialog::FileFilter,
    geometry::DevicePixels,
    picker::{FilePickRequest, PickRequest},
    platform::Lifecycle,
    prelude::*,
    time::unix_ms,
};

use super::{
    packs, panel,
    tray::{self, Tray},
};
use crate::{
    chat::{self, words},
    icons,
    look::Look,
    media::{self, recorder},
    nav::{self, Route},
    permit::{self, Need},
    stickers::{Sticker, shelf},
    supabase::db::Kind,
    ui,
};

const MAX_LENGTH: u32 = 4000;
const MAX_FILES: u32 = 10;
/// The longer side of pictures sent.
const PICTURE_SIZE: i32 = 1600;
const MAX_RECORDING: f64 = 300.0;

/// What the composer writes to.
#[derive(Clone, Copy)]
pub(super) struct Composer {
    pub(super) look: Memo<Look>,
    pub(super) draft: Signal<String>,
    pub(super) reply: Signal<Option<String>>,
    pub(super) error: Signal<Option<&'static str>>,
    pub(super) editing: Signal<Option<Editing>>,
    /// Polls are for groups.
    pub(super) is_group: Memo<bool>,
    /// The user's messages to themselves, where a message for later is a
    /// reminder.
    pub(super) is_saved: Memo<bool>,
    /// What the server would have to read or know is not for a secret chat.
    pub(super) is_secret: Memo<bool>,
    /// The id of the voice message being recorded.
    pub(super) recording: Signal<Option<String>>,
    /// Whether a round video is being recorded.
    pub(super) rounding: Signal<bool>,
    pub(super) tray: Tray,
}

/// A message being changed.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Editing {
    pub(super) id: String,
    /// What was in the field, to go on with afterwards.
    pub(super) before: String,
}

/// Puts back what was being written.
pub(super) fn stop_editing(draft: Signal<String>, editing: Signal<Option<Editing>>) {
    if let Some(Editing { before, .. }) = editing.get_untracked() {
        batch(|| {
            draft.set(before);
            editing.set(None);
        });
    }
}

pub(super) fn composer(conversation: SharedString, state: Composer) -> impl IntoElement {
    let to = conversation.clone();
    when(
        move || state.recording.with(Option::is_some),
        move || record_bar(conversation.clone(), state),
    )
    .otherwise(move || write_bar(to.clone(), state))
}

fn write_bar(conversation: SharedString, state: Composer) -> impl IntoElement {
    let Composer { look, draft, reply, error, editing, is_group, tray, .. } = state;
    let busy = signal(false);
    let selected = signal(None::<Selection>);
    let emoji = signal(false);
    let tab = signal(panel::Tab::Stickers);
    let preview = signal(None);
    let (named_in, sent_to) = (conversation.clone(), conversation.clone());
    let send_sticker = {
        let conversation = conversation.clone();
        move |sticker: &Sticker| {
            shelf::sent(sticker);
            chat::send_sticker(&conversation, sticker, reply.get_untracked());
            reply.set(None);
        }
    };
    let (suggested, large) = (send_sticker.clone(), send_sticker.clone());
    let written = computed(move || draft.with(|draft| !draft.trim().is_empty()));
    let now = signal(unix_ms());
    let wait = {
        let conversation = conversation.clone();
        // An old message may be changed all the while.
        computed(move || if editing.with(Option::is_some) { 0 } else { chat::slow_wait(&conversation, now.get()) })
    };
    if is_group.get_untracked() {
        let conversation = conversation.clone();
        spawn(async move {
            loop {
                timer(Duration::from_secs(1)).await;
                if untracked(|| chat::slow_seconds(&conversation)) > 0 {
                    now.set(unix_ms());
                }
            }
        });
    }
    let ready = computed(move || (written.get() || tray.any()) && !busy.get() && wait.get() == 0);
    let submit = {
        let conversation = conversation.clone();
        move || {
            if let Some(Editing { id, .. }) = editing.get_untracked() {
                let (conversation, body) = (conversation.clone(), draft.get_untracked());
                ui::attempt(busy, error, async move {
                    chat::edit(&conversation, &id, &body).await?;
                    stop_editing(draft, editing);
                    Ok(())
                });
                return;
            }
            send_written(&conversation, state, false);
        }
    };
    let (quiet_to, cell) = (conversation.clone(), Owner::current());
    let quietly = move || {
        // Nobody is told of the user's own notes anyway.
        if editing.with_untracked(Option::is_some) || state.is_saved.get_untracked() {
            return;
        }
        let conversation = quiet_to.clone();
        cell.run(|| spawn(send_quietly(conversation, state)));
    };
    let line = ui::bar()
        .child(when(
            move || editing.with(Option::is_none),
            move || {
                round_button(icons::PLUS, tr!("Gửi ảnh, video hoặc file"), look, move || {
                    emoji.set(false);
                    tray.toggle();
                })
            },
        ))
        .child(
            view()
                .flex_1()
                .child(
                    ui::bar_field(tr!("Nhắn tin"), draft)
                        .max_length(MAX_LENGTH)
                        .max_h(px(132.0))
                        // The keyboard takes the place of the panel.
                        .on_focus(move || {
                            emoji.set(false);
                            tray.open.set(false);
                        })
                        .on_selection_change(move |&at: &Selection| selected.set((at.start < at.end).then_some(at)))
                        .pr(px(48.0)),
                )
                .child(when(
                    move || editing.with(Option::is_none),
                    move || {
                        button()
                            .on_press(move || {
                                dismiss_keyboard();
                                tray.open.set(false);
                                emoji.update(|shown| *shown = !*shown);
                            })
                            .accessibility_label(tr!("Biểu cảm"))
                            .absolute()
                            .right(px(2.0))
                            .bottom(px(1.0))
                            .p(px(10.0))
                            .active(|s| s.opacity(0.6))
                            .child(ui::icon(icons::SMILEY, 24.0).text_color(move || {
                                if emoji.get() { look.get().strong() } else { theme().muted_foreground }
                            }))
                    },
                )),
        )
        .child(
            when(
                move || recorder::AVAILABLE && !written.get() && !tray.any() && editing.with(Option::is_none),
                move || ui::wave_button(icons::MICROPHONE, tr!("Ghi tin thoại"), look, || true, move || {
                    spawn(record(state));
                }),
            )
            .otherwise(move || ui::send_or_hold(look, ready, submit.clone(), quietly.clone())),
        );
    let panel = move || emoji.get() && editing.with(Option::is_none);
    view()
        .child(when(is_group, move || panel::people(named_in.clone(), draft)))
        .child(when(move || editing.with(Option::is_none), move || panel::quick(draft)))
        .child(when(
            move || editing.with(Option::is_none) && !state.is_secret.get(),
            move || packs::suggested(draft, preview, suggested.clone()),
        ))
        .child(packs::large(preview, large))
        .child(when(move || editing.with(Option::is_none), move || tray::waiting(tray)))
        .child(when(move || selected.with(Option::is_some) && written.get(), move || styles(draft, selected)))
        .child(when(move || wait.get() > 0, move || {
            let left = move || tr!("Chế độ chậm: gửi được sau {0}", ui::clock(f64::from(wait.get())));
            view().items_center().pt_2().child(ui::hint(left))
        }))
        // The panel under it is what keeps off the edge of the screen then.
        .child(
            ui::floating(line)
                .style_when(panel, |s| s.pb(px(0.0)))
                .style_when(move || tray.open.get(), |s| s.pb(px(8.0))),
        )
        .child(when(move || tray.open.get(), || view().h(move || px(tray::resting()))))
        .child(when(
            panel,
            move || {
                let conversation = sent_to.clone();
                // Android's back button closes it first, but not from under a page.
                let room = Route::Room(conversation.to_string());
                on_back_press(move || {
                    let here = nav::is_on_top(&room);
                    if here {
                        emoji.set(false);
                    }
                    here
                });
                let own_to = conversation.clone();
                panel::emoji(
                    tab,
                    state.is_secret,
                    error,
                    preview,
                    move |emoji| {
                        chat::send(&conversation, emoji, reply.get_untracked());
                        reply.set(None);
                    },
                    send_sticker.clone(),
                    move |id| {
                        chat::send_own_sticker(&own_to, id, reply.get_untracked());
                        reply.set(None);
                    },
                )
            },
        ))
}

/// Sends what is chosen and what is written.
fn send_written(conversation: &str, state: Composer, silent: bool) {
    let Composer { draft, reply, tray, .. } = state;
    if untracked(|| tray.any()) {
        // The words would come before the wait of slow mode is over.
        let slowed = untracked(|| chat::is_slowed(conversation));
        let words = if slowed { String::new() } else { draft.get_untracked() };
        tray.send(conversation, words, silent, state);
        if slowed {
            return;
        }
    } else {
        chat::send_text(conversation, &draft.get_untracked(), reply.get_untracked(), silent);
    }
    draft.set(String::new());
    reply.set(None);
}

/// Offers to send what is chosen and written without a notification for the others.
async fn send_quietly(conversation: SharedString, state: Composer) {
    let menu = alert_dialog().title(tr!("Gửi tin này")).action_sheet().action("quietly", tr!("Gửi không thông báo"));
    let Ok(answer) = menu.cancel("cancel", tr!("Hủy")).show().await else {
        return;
    };
    if answer.action.as_deref() == Some("quietly") {
        send_written(&conversation, state, true);
    }
}

/// How the selected words are to look.
fn styles(draft: Signal<String>, selected: Signal<Option<Selection>>) -> impl IntoElement {
    let choice = move |icon: &'static str, label: &'static str, mark: &'static str| {
        ui::icon_button(icon, label, move || {
            let Some(at) = selected.get_untracked() else {
                return;
            };
            if let Some(marked) = words::mark(&draft.get_untracked(), at.start, at.end, mark) {
                batch(|| {
                    draft.set(marked);
                    selected.set(None);
                });
            }
        })
    };
    super::strip(view())
        .flex_row()
        .justify_around()
        .px_2()
        .child(choice(icons::TEXT_B, tr!("Đậm"), words::BOLD))
        .child(choice(icons::TEXT_ITALIC, tr!("Nghiêng"), words::ITALIC))
        .child(choice(icons::TEXT_STRIKETHROUGH, tr!("Gạch ngang"), words::STRIKE))
        .child(choice(icons::CODE, tr!("Chữ đều"), words::MONO))
        .child(choice(icons::EYE_SLASH, tr!("Che"), words::SECRET))
}

fn round_button(
    icon: &'static str,
    label: &'static str,
    look: Memo<Look>,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .on_press(on_press)
        .accessibility_label(label)
        .flex_shrink_0()
        .size(px(48.0))
        .rounded(px(24.0))
        .items_center()
        .justify_center()
        .bg(move || look.get().soft())
        .transition_transform()
        .ease_spring(ui::springy())
        .active(|s| s.scale(0.92))
        .child(ui::icon(icon, 24.0).text_color(move || look.get().strong()))
}

/// What the system's own chooser is asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum What {
    Pictures,
    /// A picture that is seen once.
    Once,
    Videos,
    File,
}

/// Lets the user pick pictures or files with the system's chooser, and sends them.
pub(super) async fn attach(conversation: SharedString, Composer { reply, error, tray, .. }: Composer, what: What) {
    let once = what == What::Once;
    let (files, kind) = match what {
        What::Pictures | What::Once => {
            let mut request = PickRequest::new(!once, if once { 1 } else { MAX_FILES });
            request.max_dimension = Some(DevicePixels(PICTURE_SIZE));
            request.quality = Some(percentage(0.8));
            (pick_images(request).await, Kind::Image)
        }
        What::File => {
            let request = FilePickRequest::new(true, MAX_FILES).max_size(media::MAX_BYTES);
            (pick_files(request).await, Kind::File)
        }
        What::Videos => {
            let videos = FileFilter::new("Video", ["mp4", "m4v", "mov", "webm", "3gp", "mkv"]);
            let request = FilePickRequest::new(true, MAX_FILES).max_size(media::MAX_VIDEO_BYTES).filter(videos);
            (pick_files(request).await, Kind::File)
        }
    };
    if files.is_empty() {
        return;
    }
    let answered = reply.get_untracked();
    let all = chat::send_files(&conversation, files, kind, answered, once);
    let _ = reply.try_set(None);
    if !all {
        let _ = error.try_set(Some(if what == What::Videos && media::MAX_VIDEO_BYTES > media::MAX_BYTES {
            tr!("Có video không gửi được: rỗng, hoặc lớn hơn 100 MB.")
        } else {
            tr!("Có file không gửi được: rỗng, hoặc lớn hơn 25 MB.")
        }));
    }
    // The last: this ends with the tray it was asked from.
    let _ = tray.open.try_set(false);
}

async fn record(Composer { recording, error, .. }: Composer) {
    permit::asking(Need::Microphone);
    if !recorder::allowed().await {
        permit::refused(Need::Microphone);
        let _ = error.try_set(Some(tr!("Cần quyền micro. Bật trong Cài đặt của máy.")));
        return;
    }
    let id = uuid::Uuid::new_v4().to_string();
    let started = media::place(&id).is_some_and(|path| recorder::start(&path));
    let _ = if started {
        recording.try_set(Some(id))
    } else {
        error.try_set(Some(tr!("Không ghi âm được. Có thể ứng dụng khác đang dùng micro.")))
    };
}

/// Ends a recording with the bar it belongs to, also when the page is left.
struct Recording {
    id: String,
    sent: Rc<Cell<bool>>,
}

impl Drop for Recording {
    fn drop(&mut self) {
        recorder::stop();
        if !self.sent.get() {
            media::discard(&self.id);
        }
    }
}

fn record_bar(conversation: SharedString, state: Composer) -> impl IntoElement {
    let Composer { reply, error, recording, .. } = state;
    let id = recording.get_untracked().unwrap_or_default();
    let sent = Rc::new(Cell::new(false));
    let elapsed = signal(0.0_f64);
    let stopped = signal(false);
    {
        let recording = Recording { id: id.clone(), sent: sent.clone() };
        let begun = unix_ms();
        spawn(async move {
            // Held for as long as the bar shows.
            let _recording = recording;
            loop {
                timer(Duration::from_millis(250)).await;
                if stopped.get_untracked() {
                    continue;
                }
                elapsed.set((unix_ms() - begun) / 1000.0);
                // The microphone is only for the app in front.
                let away = untracked(lifecycle) != Lifecycle::Active;
                if away || elapsed.get_untracked() >= MAX_RECORDING {
                    recorder::stop();
                    stopped.set(true);
                }
            }
        });
    }
    let send = move || {
        if !stopped.get_untracked() {
            recorder::stop();
        }
        let seconds = elapsed.get_untracked();
        if seconds < 1.0 {
            error.set(Some(tr!("Tin thoại quá ngắn.")));
        } else if chat::send_voice(&conversation, &id, seconds, reply.get_untracked()) {
            sent.set(true);
            reply.set(None);
        } else {
            error.set(Some(tr!("Không ghi âm được.")));
        }
        recording.set(None);
    };
    ui::floating(ui::bar()
        .items_center()
        .child(
            view()
                .flex_1()
                .flex_row()
                .items_center()
                .gap_2()
                .px_2()
                .child(
                    ui::changing_icon(move || if stopped.get() { icons::STOP_FILL } else { icons::RECORD_FILL }, 20.0)
                        .text_color(move || theme().destructive),
                )
                .child(
                    text(move || ui::clock(elapsed.get()))
                        .text_size(px(16.0))
                        .text_color(move || theme().destructive),
                ),
        )
        .child(ui::text_button(tr!("Hủy"), move || recording.set(None)))
        .child(ui::send_button(state.look, || true, send)))
}
