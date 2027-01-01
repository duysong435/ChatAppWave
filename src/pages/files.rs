//! The pictures, files and voice messages sent in a conversation.

use nsh_base::{button, theme};
use nsh_core::{element::NavPage, prelude::*};

use super::room::attachment::{bytes, press};
use crate::{
    chat, icons,
    language,
    media::{self, File},
    nav::Origin,
    people, session,
    supabase::{
        ApiError,
        db::{self, Attachment, Kind, Row},
    },
    ui,
};

const PICTURE: f32 = 104.0;

/// The files of one kind, as far as they were loaded.
#[derive(Clone, Copy)]
struct Found {
    kind: Kind,
    rows: Signal<Vec<Row>>,
    /// `None` until first loaded.
    more: Signal<Option<bool>>,
    busy: Signal<bool>,
    error: Signal<Option<&'static str>>,
}

impl Found {
    fn new(kind: Kind) -> Self {
        Self { kind, rows: signal(Vec::new()), more: signal(None), busy: signal(false), error: signal(None) }
    }

    /// Its first page, once.
    fn open(self, conversation: SharedString) {
        if self.more.get_untracked().is_none() {
            self.load(conversation);
        }
    }

    fn load(self, conversation: SharedString) {
        ui::attempt(self.busy, self.error, async move { self.fetch(&conversation).await });
    }

    async fn fetch(self, conversation: &str) -> Result<(), ApiError> {
        let before = self.rows.with_untracked(|rows| rows.last().map(|row| row.seq));
        let token = session::token().await?;
        let next = db::messages_with_files(&token, conversation, self.kind, before).await?;
        // The page may be closed by now.
        let _ = self.more.try_set(Some(next.len() == db::PAGE));
        let mut rows = self.rows.with_untracked(Clone::clone);
        rows.extend(next);
        let _ = self.rows.try_set(rows);
        Ok(())
    }
}

pub(crate) fn files(conversation: String, first: Kind) -> NavPage {
    let id = SharedString::from(conversation);
    let lists = [Kind::Image, Kind::File, Kind::Voice].map(Found::new);
    let shown_kind = signal(first);
    let of = move |kind: Kind| lists.into_iter().find(|found| found.kind == kind);
    if let Some(found) = of(first) {
        found.open(id.clone());
    }
    let choice = |label: &'static str, kind: Kind| {
        let id = id.clone();
        button()
            .flex_1()
            .items_center()
            .py_2()
            .border_b(px(2.0))
            .border_color(move || if shown_kind.get() == kind { theme().primary } else { theme().border })
            .on_press(move || {
                shown_kind.set(kind);
                if let Some(found) = of(kind) {
                    found.open(id.clone());
                }
            })
            .child(text(label).font_weight(FontWeight::MEDIUM).text_color(move || {
                if shown_kind.get() == kind { theme().primary } else { theme().muted_foreground }
            }))
    };
    let tabs = view()
        .flex_row()
        .child(choice(language::either("Ảnh", "Photos"), Kind::Image))
        .child(choice(language::either("File", "Files"), Kind::File))
        .child(choice(tr!("Tin thoại"), Kind::Voice));
    ui::titled_page(tr!("File đã gửi")).child(ui::scroll_body(
        view().child(tabs).child(dynamic(move || match of(shown_kind.get()) {
            Some(found) => shown(id.clone(), found).into_element(),
            None => view().into_element(),
        })),
    ))
}

fn shown(conversation: SharedString, found: Found) -> impl IntoElement {
    let Found { kind, rows, more, busy, error } = found;
    let pictures = kind == Kind::Image;
    let of = conversation.clone();
    let items = each(
        move || rows.get(),
        |row: &Row| row.id.clone(),
        move |row, _| {
            let row = row.get_untracked();
            match row.attachment.clone() {
                Some(file) if pictures => picture(file, origin(&of, &row), error).into_element(),
                Some(file) => line(&of, &row, file, error).into_element(),
                None => view().into_element(),
            }
        },
    );
    let list = if pictures { view().flex_row().flex_wrap().gap_2() } else { view().gap_1() };
    view()
        .gap_3()
        .child(ui::error_line(error))
        .child(when(
            move || rows.with(Vec::is_empty) && error.get().is_none(),
            move || {
                ui::hint(move || match more.get() {
                    None => tr!("Đang tải…"),
                    Some(_) => match kind {
                        Kind::Image => tr!("Chưa có ảnh nào."),
                        Kind::File => tr!("Chưa có file nào."),
                        Kind::Voice => tr!("Chưa có tin thoại nào."),
                    },
                })
            },
        ))
        .child(list.child(items))
        .child(when(
            move || !busy.get() && (more.get() == Some(true) || error.get().is_some()),
            move || {
                let conversation = conversation.clone();
                view().items_center().child(ui::text_button(
                    move || if error.get().is_some() { tr!("Thử lại") } else { tr!("Xem thêm") },
                    move || found.load(conversation.clone()),
                ))
            },
        ))
}

/// The name comes with the row: who left the group is known by nothing else.
fn origin(conversation: &str, row: &Row) -> Origin {
    Origin { name: sender(conversation, row), ..Origin::message(conversation, &row.sender_id, &row.created_at) }
}

fn sender(conversation: &str, row: &Row) -> String {
    match &row.sender {
        Some(sender) if row.sender_id != session::user_id() => {
            untracked(|| people::nickname(&row.sender_id)).unwrap_or_else(|| sender.display_name.clone())
        }
        _ => untracked(|| chat::who(conversation, &row.sender_id)),
    }
}

fn picture(attachment: Attachment, from: Origin, error: Signal<Option<&'static str>>) -> impl IntoElement {
    media::want(&attachment);
    let pressed = attachment.clone();
    let file = computed(move || media::file(&attachment));
    button()
        .size(px(PICTURE))
        .rounded(px(8.0))
        .items_center()
        .justify_center()
        .bg(move || theme().muted)
        .on_press(move || press(&pressed, &from, error))
        .child(
            view().label(tr!("Ảnh")).child(
                when(
                    move || file.with(|file| matches!(file, File::Here(_))),
                    move || {
                        image(move || match file.get() {
                            File::Here(path) => path,
                            _ => String::new(),
                        })
                        .size(px(PICTURE))
                        .rounded(px(8.0))
                        .object_fit(ResizeMode::Cover)
                    },
                )
                .otherwise(move || {
                    ui::hint(move || if file.with(|file| *file == File::Failed) { tr!("Tải lại") } else { "…" })
                }),
            ),
        )
}

fn line(
    conversation: &str,
    row: &Row,
    attachment: Attachment,
    error: Signal<Option<&'static str>>,
) -> impl IntoElement {
    let voice = attachment.kind == Kind::Voice;
    if voice {
        media::want(&attachment);
    }
    let length = ui::clock(attachment.duration.unwrap_or(0.0));
    let title = if voice {
        tr!("Tin thoại {length}", length)
    } else if attachment.is_round() {
        tr!("Video tròn {length}", length)
    } else {
        attachment.name.clone()
    };
    let icon = match &attachment {
        _ if voice => icons::MICROPHONE,
        file if file.is_video() => icons::VIDEO_CAMERA_FILL,
        _ => icons::FILE_TEXT,
    };
    let from = origin(conversation, row);
    let about = format!("{} · {} · {}", from.name, ui::moment(&row.created_at), bytes(attachment.size));
    button()
        .flex_row()
        .items_center()
        .gap_3()
        .py_2()
        .active(|s| s.opacity(0.6))
        .on_press(move || press(&attachment, &from, error))
        .child(
            view()
                .size(px(44.0))
                .flex_shrink_0()
                .rounded(px(12.0))
                .items_center()
                .justify_center()
                .bg(move || theme().accent)
                .child(ui::icon(icon, 23.0).text_color(move || theme().primary)),
        )
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    text(title)
                        .number_of_lines(1)
                        .text_size(px(16.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || theme().foreground),
                )
                .child(ui::hint(about).number_of_lines(1)),
        )
}
