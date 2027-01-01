//! One picture, as large as the screen, with who sent it and what can be done with
//! it; also one that is seen once.

use std::time::Duration;

use nsh_base::{alert_dialog, button, nav_page};
use nsh_core::{StatusBarSetting, color::rgba, element::NavPage, prelude::*};

use super::room::REACTIONS;
use crate::{
    chat::{self, Message},
    export, icons,
    media::{self, File},
    nav::{self, Goes, Origin, Route},
    report, session, stars,
    supabase::{ApiError, db::Attachment},
    ui,
};

/// These pages are dark in the light theme too, as a picture is seen best.
pub(super) const BLACK: u32 = 0x0000_0000;
pub(super) const WHITE: u32 = 0x00ff_ffff;
/// Behind what is pressed on them.
pub(super) const DARK: u32 = 0x002a_2a2c;
/// What is given most, one press away.
const QUICK: [&str; 3] = [REACTIONS[1], REACTIONS[2], REACTIONS[0]];
const MAX_ZOOM: f32 = 5.0;
/// How close two taps bring a picture.
const CLOSER: f32 = 2.5;
/// The shorter side of a picture with many details, in pixels.
const DETAILED: f64 = 720.0;
pub(super) const SAVED: &str = "Đã lưu vào thư viện ảnh.";
pub(super) const NOT_SAVED: &str = "Máy này không lưu được. Cần Android 10 trở lên và còn chỗ trống.";

/// What the user is told for a moment.
pub(super) type Notice = Signal<Option<&'static str>>;

/// What the bars over a picture share with its page.
#[derive(Clone, Copy)]
struct Shared {
    /// What a button began goes on when its bar is hidden.
    page: Owner,
    file: Memo<File>,
    /// The message of the picture, while it can be answered.
    message: Memo<Option<Message>>,
    notice: Notice,
}

pub(crate) fn picture(attachment: Attachment, from: Origin) -> NavPage {
    media::want(&attachment);
    let file = {
        let attachment = attachment.clone();
        computed(move || media::file(&attachment))
    };
    // The bars over the picture: a tap hides them, and shows them again.
    let bars = signal(true);
    let notice: Notice = signal(None);
    let message = {
        let (conversation, id) = (from.conversation.clone(), attachment.message_id().to_owned());
        computed(move || {
            let message = conversation.as_ref().and_then(|of| chat::message(of, &id));
            message.filter(|message| message.seq.is_some() && !message.recalled)
        })
    };
    let shared = Shared { page: Owner::current(), file, message, notice };
    dark_page(move || !bars.get()).child(
        view()
            .flex_1()
            .bg(rgb(BLACK))
            .child(shown(attachment.clone(), file, bars))
            .child(when(move || bars.get(), {
                let (attachment, from) = (attachment.clone(), from.clone());
                move || top(attachment.clone(), from.clone(), shared)
            }))
            .child(when(move || bars.get(), move || bottom(attachment.clone(), from.clone(), shared)))
            .child(noticed(notice)),
    )
}

/// A black page as large as the screen, under the bar of the system.
pub(super) fn dark_page(whole: impl Fn() -> bool + 'static) -> NavPage {
    nav_page()
        .header_visible(false)
        .status_bar(move || StatusBarSetting::from(StatusBarStyle::Light).hidden(whole()))
}

/// The picture. Two fingers or two taps bring it closer.
fn shown(attachment: Attachment, file: Memo<File>, bars: Signal<bool>) -> impl IntoElement {
    let area = element_ref();
    let zoomed = signal(1.0_f32);
    scroll()
        .element_ref(&area)
        .absolute()
        .inset_0()
        .zoom_range(1.0, MAX_ZOOM)
        .on_scroll(move |event: &ScrollEvent| zoomed.set(event.zoom_scale))
        .child(
            view()
                .w(move || window().width)
                .h(move || window().height)
                .items_center()
                .justify_center()
                .label(tr!("Ảnh toàn màn hình"))
                .on_press(move |press: &PressEvent| {
                    bars.update(|bars| *bars = !*bars);
                    if press.clicks == 2 {
                        let to = if zoomed.get_untracked() > 1.05 { 1.0 } else { CLOSER };
                        zoomed.set(to);
                        area.zoom_to(to, Some(press.position), true);
                    }
                })
                .child(dynamic(move || match file.get() {
                    File::Here(path) => {
                        image(path).w_full().h_full().object_fit(ResizeMode::Contain).into_element()
                    }
                    File::Loading => said(tr!("Đang tải ảnh…")).into_element(),
                    File::Failed => {
                        let attachment = attachment.clone();
                        button()
                            .on_press(move || media::want_again(&attachment))
                            .p_4()
                            .child(said(tr!("Không tải được. Chạm để thử lại.")))
                            .into_element()
                    }
                })),
        )
}

pub(super) fn said(words: impl IntoReactive<SharedString>) -> Text {
    text(words).text_size(px(15.0)).text_color(rgb(WHITE))
}

/// Over the lower end of the page, for a moment.
pub(super) fn noticed(notice: Notice) -> impl IntoElement {
    effect(move || {
        if notice.get().is_some() {
            spawn(async move {
                timer(Duration::from_secs(3)).await;
                let _ = notice.try_set(None);
            });
        }
    });
    when(
        move || notice.get().is_some(),
        move || {
            view()
                .absolute()
                .left(px(24.0))
                .right(px(24.0))
                .bottom(move || safe_area().bottom + px(96.0))
                .items_center()
                .pointer_events(PointerEvents::None)
                .child(
                    view()
                        .px_4()
                        .py(px(10.0))
                        .rounded(px(20.0))
                        .bg(rgb(DARK))
                        .child(said(move || notice.get().unwrap_or_default()).text_center()),
                )
        },
    )
}

/// An icon on a dark page, which says what it does.
pub(super) fn tool(source: &'static str, label: &'static str, on_press: impl Fn() + 'static) -> impl IntoElement {
    button()
        .on_press(on_press)
        .accessibility_label(label)
        .size(px(48.0))
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .active(|s| s.opacity(0.5))
        .child(ui::icon(source, 26.0).text_color(rgb(WHITE)))
}

/// Puts a file of the app into the device's gallery, and says how it went.
fn keep(path: String, notice: Notice) {
    spawn(async move {
        let read = media::on_thread(move || std::fs::read(path).ok()).await.flatten();
        let saved = match read {
            Some(bytes) => export::picture(bytes).await,
            None => false,
        };
        let _ = notice.try_set(Some(tr!(if saved { SAVED } else { NOT_SAVED })));
    });
}

fn top(attachment: Attachment, from: Origin, shared: Shared) -> impl IntoElement {
    let Shared { page, file, message, notice } = shared;
    let (name, user) = (from.name.clone(), from.user.clone());
    let shown_name = if name.is_empty() { tr!("Người dùng Wave").to_owned() } else { name.clone() };
    let sent = from.at.clone();
    let choose = move || {
        if let (Some(conversation), Some(message)) = (from.conversation.clone(), message.get_untracked()) {
            let attachment = attachment.clone();
            page.run(|| {
                spawn(async move {
                    if let Err(problem) = more(conversation, message, attachment, notice).await {
                        let _ = notice.try_set(Some(problem.message()));
                    }
                });
            });
        }
    };
    view()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .right(px(0.0))
        .bg(rgba(0x0000_0099))
        .pt(move || safe_area().top)
        .child(
            view()
                .h(px(60.0))
                .flex_row()
                .items_center()
                .px_1()
                .child(tool(icons::ARROW_LEFT, tr!("Quay lại"), nav::pop))
                .child(ui::small_avatar(move || name.clone(), move || Some(user.clone()), 40.0))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .px_3()
                        .child(said(shown_name).number_of_lines(1).text_size(px(17.0)).font_weight(FontWeight::SEMIBOLD))
                        .child(said(ui::ago(&sent)).number_of_lines(1).text_size(px(13.0)).opacity(0.7)),
                )
                .child(when(
                    move || export::AVAILABLE && file.with(|file| matches!(file, File::Here(_))),
                    move || {
                        tool(icons::DOWNLOAD_SIMPLE, tr!("Lưu ảnh về máy"), move || {
                            if let File::Here(path) = file.get_untracked() {
                                page.run(|| keep(path, notice));
                            }
                        })
                    },
                ))
                .child(when(
                    move || message.with(Option::is_some),
                    move || tool(icons::DOTS_THREE_VERTICAL, tr!("Thêm"), choose.clone()),
                )),
        )
}

/// What else can be done with the message of a picture.
async fn more(conversation: String, message: Message, attachment: Attachment, notice: Notice) -> Result<(), ApiError> {
    let id = message.id.clone();
    let mine = message.sender_id == session::user_id();
    let starred = untracked(|| stars::on(&id));
    let is_saved = untracked(|| chat::conversation(&conversation)).is_some_and(|of| of.is_saved);
    let secret = attachment.key.is_some();
    let mut sheet = alert_dialog().title(tr!("Ảnh")).action_sheet();
    if !secret {
        sheet = sheet.action("star", if starred { tr!("Bỏ dấu sao") } else { tr!("Đánh dấu sao") });
    }
    if !is_saved && !secret {
        sheet = sheet.action("keep", tr!("Lưu vào Tin nhắn đã lưu"));
    }
    sheet = if mine { sheet.destructive("recall", tr!("Thu hồi")) } else { sheet.destructive("report", tr!("Báo cáo")) };
    let answer = sheet.cancel("cancel", tr!("Hủy")).show().await.ok().and_then(|answer| answer.action);
    match answer.as_deref() {
        Some("star") => {
            stars::set(&id, !starred).await?;
            let _ = notice.try_set(Some(if starred { tr!("Đã bỏ dấu sao.") } else { tr!("Đã đánh dấu sao.") }));
        }
        Some("keep") => {
            let saved = chat::open_saved().await?;
            chat::forward(&message, &[saved]);
            let _ = notice.try_set(Some(tr!("Đã lưu vào Tin nhắn đã lưu.")));
        }
        Some("recall") => {
            if ui::confirm(tr!("Thu hồi ảnh này với mọi người?"), tr!("Thu hồi")).await {
                chat::recall(&conversation, &id).await?;
                nav::leave_picture(&attachment);
            }
        }
        // Who looks at reports could not see a secret one.
        Some("report") => report::ask(&message.sender_id, (!secret).then_some(&*id)).await?,
        _ => {}
    }
    Ok(())
}

fn bottom(attachment: Attachment, from: Origin, shared: Shared) -> impl IntoElement {
    let Shared { file, message, .. } = shared;
    // Reactions are in the open, and the server cannot pass on what it cannot open.
    let secret = attachment.key.is_some();
    let detailed = attachment.width.zip(attachment.height).is_some_and(|(width, height)| width.min(height) >= DETAILED);
    // One that moves would come out still.
    let still = attachment.mime != "image/gif";
    let edit = {
        let to = from.conversation.clone().map_or(Goes::Nowhere, Goes::To);
        move || nav::push(Route::EditPicture(attachment.clone(), to.clone()))
    };
    let conversation = from.conversation.unwrap_or_default();
    let of = conversation.clone();
    view()
        .absolute()
        .bottom(px(0.0))
        .left(px(0.0))
        .right(px(0.0))
        .bg(rgba(0x0000_0099))
        .pb(move || safe_area().bottom)
        .child(
            view()
                .h(px(76.0))
                .flex_row()
                .items_center()
                .px_4()
                .gap(px(10.0))
                .child(view().flex_1().items_start().child(detailed.then(|| {
                    view()
                        .label(tr!("Ảnh độ nét cao"))
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(6.0))
                        .border(px(1.5))
                        .border_color(rgb(WHITE))
                        .child(said("HD").text_size(px(13.0)).font_weight(FontWeight::BOLD))
                })))
                .child(when(
                    move || !secret && message.with(Option::is_some),
                    move || {
                        let given = QUICK.map(|emoji| reaction(emoji, of.clone(), shared).into_element());
                        view().flex_row().gap(px(10.0)).children(given)
                    },
                ))
                .child(
                    view()
                        .flex_1()
                        .flex_row()
                        .justify_end()
                        .gap(px(10.0))
                        .child(when(
                            move || still && file.with(|file| matches!(file, File::Here(_))),
                            move || round(icons::PENCIL_SIMPLE, tr!("Chỉnh sửa"), (WHITE, DARK), edit.clone()),
                        ))
                        .child(when(
                            move || !secret && message.with(Option::is_some),
                            move || {
                                let conversation = conversation.clone();
                                round(icons::ARROW_BEND_UP_RIGHT, tr!("Chuyển tiếp"), (BLACK, WHITE), move || {
                                    if let Some(message) = message.get_untracked() {
                                        nav::push(Route::Forward(conversation.clone(), vec![message.id]));
                                    }
                                })
                            },
                        )),
                ),
        )
}

/// A round button of an icon in the first color on the second.
pub(super) fn round(
    source: &'static str,
    label: &'static str,
    (ink, face): (u32, u32),
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .on_press(on_press)
        .accessibility_label(label)
        .size(px(44.0))
        .rounded(px(22.0))
        .items_center()
        .justify_center()
        .bg(rgb(face))
        .active(|s| s.opacity(0.6))
        .child(ui::icon(source, 23.0).text_color(rgb(ink)))
}

/// Gives the message a reaction, or takes it back: the one given is marked.
fn reaction(emoji: &'static str, conversation: String, shared: Shared) -> impl IntoElement {
    let Shared { page, message, notice, .. } = shared;
    let given = computed(move || {
        message.with(|message| {
            message.as_ref().is_some_and(|message| message.reactions.get(&session::user_id()).is_some_and(|of| of == emoji))
        })
    });
    let busy = signal(false);
    button()
        .on_press(move || {
            if let Some(message) = message.get_untracked() {
                let conversation = conversation.clone();
                page.run(|| ui::attempt(busy, notice, async move { chat::react(&conversation, &message.id, emoji).await }));
            }
        })
        .accessibility_label(move || {
            Some(if given.get() { tr!("{emoji}, đang chọn", emoji).into() } else { SharedString::from(emoji) })
        })
        .size(px(44.0))
        .rounded(px(22.0))
        .items_center()
        .justify_center()
        .bg(rgb(DARK))
        .border(px(2.0))
        .border_color(move || rgb(if given.get() { WHITE } else { DARK }))
        .active(|s| s.scale(0.9))
        .child(text(emoji).text_size(px(22.0)))
}

/// Opens a picture that is seen once. Its file goes when the page does.
pub(crate) fn once(conversation: String, message: String) -> NavPage {
    let page = ui::titled_page(tr!("Ảnh xem một lần"));
    let Some(attachment) = untracked(|| chat::message(&conversation, &message)).and_then(|m| m.attachment) else {
        return page;
    };
    let error = signal(None::<&'static str>);
    let file = {
        let attachment = attachment.clone();
        computed(move || media::file(&attachment))
    };
    {
        let (id, attachment) = (message.clone(), attachment.clone());
        spawn(async move {
            match chat::open_once(&conversation, &id).await {
                Ok(()) => media::want(&attachment),
                Err(problem) => drop(error.try_set(Some(problem.message()))),
            }
        });
    }
    cleanup(move || media::forget(&message));
    page.child(
        view().flex_1().items_center().justify_center().bg(rgb(0x0000_0000)).child(dynamic(move || {
            if error.get().is_some() {
                return ui::error_line(error).into_element();
            }
            match file.get() {
                File::Here(path) => {
                    image(move || path.clone()).w_full().flex_1().object_fit(ResizeMode::Contain).into_element()
                }
                File::Loading => ui::hint(tr!("Đang tải ảnh…")).into_element(),
                File::Failed => {
                    let attachment = attachment.clone();
                    ui::text_button(tr!("Không tải được. Chạm để thử lại."), move || media::want_again(&attachment)).into_element()
                }
            }
        })),
    )
}
