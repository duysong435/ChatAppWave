//! The composer: text, files and voice messages.

use std::{cell::Cell, rc::Rc, time::Duration};

use nsh_base::{alert_dialog, button, theme};
use nsh_core::{
    geometry::DevicePixels,
    picker::{FilePickRequest, PickRequest},
    platform::Lifecycle,
    prelude::*,
    time::unix_ms,
};

use crate::{
    chat, icons,
    media::{self, recorder},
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
    pub(super) draft: Signal<String>,
    pub(super) reply: Signal<Option<String>>,
    pub(super) error: Signal<Option<&'static str>>,
    /// The id of the voice message being recorded.
    pub(super) recording: Signal<Option<String>>,
}

pub(super) fn composer(conversation: SharedString, state: Composer) -> impl IntoElement {
    let to = conversation.clone();
    when(
        move || state.recording.with(Option::is_some),
        move || record_bar(conversation.clone(), state),
    )
    .otherwise(move || write_bar(to.clone(), state))
}

fn bar() -> View {
    view()
        .flex_row()
        .items_end()
        .gap_2()
        .px_3()
        .pt_2()
        .pb_safe_area_plus(px(8.0))
        .border_t_1()
        .border_color(move || theme().border)
}

fn write_bar(conversation: SharedString, state: Composer) -> impl IntoElement {
    let Composer { draft, reply, .. } = state;
    let written = computed(move || draft.with(|draft| !draft.trim().is_empty()));
    let submit = {
        let conversation = conversation.clone();
        move || {
            chat::send(&conversation, &draft.get_untracked(), reply.get_untracked());
            draft.set(String::new());
            reply.set(None);
        }
    };
    bar()
        .child(
            round_button(icons::PLUS, "Gửi ảnh hoặc file", move || {
                spawn(attach(conversation.clone(), state));
            }),
        )
        .child(
            ui::field("Nhắn tin", draft)
                .multiline(true)
                .max_length(MAX_LENGTH)
                .max_h(px(132.0))
                .flex_1(),
        )
        .child(
            when(
                move || recorder::AVAILABLE && !written.get(),
                move || round_button(icons::MICROPHONE, "Ghi tin thoại", move || {
                    spawn(record(state));
                }),
            )
            .otherwise(move || ui::send_button(move || written.get(), submit.clone())),
        )
}

fn round_button(icon: &'static str, label: &'static str, on_press: impl Fn() + 'static) -> impl IntoElement {
    button()
        .on_press(on_press)
        .accessibility_label(label)
        .size(px(46.0))
        .rounded(px(23.0))
        .items_center()
        .justify_center()
        .bg(move || theme().muted)
        .active(|s| s.opacity(0.6))
        .child(ui::icon(icon, 24.0).text_color(move || theme().primary))
}

/// Lets the user pick pictures or files, and sends them.
async fn attach(conversation: SharedString, Composer { reply, error, .. }: Composer) {
    let menu = alert_dialog().title("Gửi").action_sheet().action("image", "Ảnh").action("file", "File");
    let Ok(answer) = menu.cancel("cancel", "Hủy").show().await else {
        return;
    };
    let (files, kind) = match answer.action.as_deref() {
        Some("image") => {
            let mut request = PickRequest::new(true, MAX_FILES);
            request.max_dimension = Some(DevicePixels(PICTURE_SIZE));
            request.quality = Some(percentage(0.8));
            (pick_images(request).await, Kind::Image)
        }
        Some("file") => {
            let request = FilePickRequest::new(true, MAX_FILES).max_size(media::MAX_BYTES);
            (pick_files(request).await, Kind::File)
        }
        _ => return,
    };
    if files.is_empty() {
        return;
    }
    let answered = reply.get_untracked();
    let all = chat::send_files(&conversation, files, kind, answered);
    let _ = reply.try_set(None);
    if !all {
        let _ = error.try_set(Some("Có file không gửi được: rỗng, hoặc lớn hơn 25 MB."));
    }
}

async fn record(Composer { recording, error, .. }: Composer) {
    if !recorder::allowed().await {
        let _ = error.try_set(Some("Cần quyền micro. Bật trong Cài đặt của máy."));
        return;
    }
    let id = uuid::Uuid::new_v4().to_string();
    let started = media::place(&id).is_some_and(|path| recorder::start(&path));
    let _ = if started {
        recording.try_set(Some(id))
    } else {
        error.try_set(Some("Không ghi âm được. Có thể ứng dụng khác đang dùng micro."))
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
            error.set(Some("Tin thoại quá ngắn."));
        } else if chat::send_voice(&conversation, &id, seconds, reply.get_untracked()) {
            sent.set(true);
            reply.set(None);
        } else {
            error.set(Some("Không ghi âm được."));
        }
        recording.set(None);
    };
    bar()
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
        .child(ui::text_button("Hủy", move || recording.set(None)))
        .child(ui::send_button(|| true, send))
}
