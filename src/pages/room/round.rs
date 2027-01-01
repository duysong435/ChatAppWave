//! Records a round video over the chat: the picture of the camera in a circle,
//! up to a minute of it, sent as soon as the user says so.

mod camera;

use std::{
    cell::{Cell, RefCell},
    fs::File,
    io::Write,
    rc::Rc,
    time::Duration,
};

use nsh_base::button;
use nsh_core::{platform::Lifecycle, prelude::*, time::unix_ms};

use self::camera::{Ask, Said};
use super::compose::Composer;
use crate::{
    call, chat, icons, media,
    permit::{self, Need},
    ui,
};

pub(super) const AVAILABLE: bool = cfg!(any(target_os = "android", test));

/// In seconds. The ring in `round/page.html` takes as long to close.
const MAX: f64 = 60.0;
/// How long the page may take to hand over the end of a video.
const ENDING: Duration = Duration::from_secs(8);
const REFUSED: &str = "Cần quyền camera và micro. Bật trong Cài đặt của máy.";
const NO_CAMERA: &str = "Không mở được camera. Có thể ứng dụng khác đang dùng.";
const DARK: u32 = 0x000b_1f1d;
const WHITE: u32 = 0x00ff_ffff;
const RED: u32 = 0x00dc_2626;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    /// The camera is not there yet; the system may be asking the user.
    Opening,
    Ready,
    Recording,
    /// The last of the video is on its way.
    Ending,
    Recorded,
}

/// The file of the video; it goes with the recorder unless it was sent.
struct Clip {
    id: String,
    file: RefCell<Option<File>>,
    sent: Cell<bool>,
}

impl Clip {
    fn new() -> Self {
        let id = uuid::Uuid::new_v4().to_string();
        let file = media::place(&id).and_then(|path| File::create(path).ok());
        Self { id, file: RefCell::new(file), sent: Cell::new(false) }
    }

    fn add(&self, bytes: &[u8]) -> bool {
        self.file.borrow_mut().as_mut().is_some_and(|file| file.write_all(bytes).is_ok())
    }
}

impl Drop for Clip {
    fn drop(&mut self) {
        // Windows removes no file that is open.
        self.file.take();
        if !self.sent.get() {
            media::discard(&self.id);
        }
    }
}

pub(super) fn recorder(conversation: SharedString, state: Composer) -> impl IntoElement {
    let Composer { reply, error, rounding, .. } = state;
    let page = element_ref();
    let stage = signal(Stage::Opening);
    let elapsed = signal(0.0_f64);
    let begun = signal(0.0_f64);
    let sending = signal(false);
    let clip = Rc::new(Clip::new());
    let mime = Rc::new(RefCell::new(String::new()));
    media::quiet();
    permit::asking(Need::CameraAndMicrophone);

    let close = move |problem: Option<&'static str>| {
        if problem.is_some() {
            let _ = error.try_set(problem);
        }
        let _ = rounding.try_set(false);
    };
    let deliver = {
        let (clip, mime) = (clip.clone(), mime.clone());
        move || {
            let seconds = elapsed.get_untracked();
            if seconds < 1.0 {
                close(Some(tr!("Video quá ngắn.")));
                return;
            }
            clip.file.take();
            let sent = chat::send_round(&conversation, &clip.id, &mime.borrow(), seconds, reply.get_untracked());
            clip.sent.set(sent);
            if sent {
                reply.set(None);
            }
            close((!sent).then_some(tr!("Không quay được video.")));
        }
    };
    let hear: Rc<dyn Fn(Said)> = {
        let deliver = deliver.clone();
        Rc::new(move |said| match said {
            // What is still under way when the recorder closes.
            _ if !rounding.try_get().unwrap_or_default() => {}
            Said::Ready => {
                stage.set(Stage::Ready);
                // That was the last time.
                if matches!(error.get_untracked(), Some(said) if [REFUSED, NO_CAMERA].map(|of| tr!(of)).contains(&said)) {
                    error.set(None);
                }
            }
            Said::Started { mime: kind } => {
                *mime.borrow_mut() = kind;
                begun.set(unix_ms());
                stage.set(Stage::Recording);
            }
            Said::Part { data } => {
                if !camera::bytes(&data).is_some_and(|bytes| clip.add(&bytes)) {
                    close(Some(tr!("Không lưu được video. Có thể máy hết chỗ trống.")));
                }
            }
            Said::Done => {
                stage.set(Stage::Recorded);
                if sending.get_untracked() {
                    deliver();
                }
            }
            Said::Error { name } => {
                log::warn!("round: the camera failed: {name}");
                close(Some(if name == "NotAllowedError" {
                    permit::refused(Need::CameraAndMicrophone);
                    tr!(REFUSED)
                } else {
                    tr!(NO_CAMERA)
                }));
            }
        })
    };
    let ask = {
        let hear = hear.clone();
        move |what: Ask| camera::ask(page, &hear, what)
    };
    let owner = Owner::current();
    let stop = {
        let ask = ask.clone();
        move || {
            stage.set(Stage::Ending);
            ask(Ask::Stop);
            owner.run(|| {
                spawn(async move {
                    timer(ENDING).await;
                    if stage.try_get() == Some(Stage::Ending) {
                        close(Some(tr!("Không quay được video.")));
                    }
                })
            });
        }
    };
    {
        let stop = stop.clone();
        spawn(async move {
            loop {
                timer(Duration::from_millis(200)).await;
                // The camera is only for the app in front.
                let away = untracked(lifecycle) != Lifecycle::Active;
                match stage.get_untracked() {
                    Stage::Recording => {
                        elapsed.set(((unix_ms() - begun.get_untracked()) / 1000.0).min(MAX));
                        if away || elapsed.get_untracked() >= MAX {
                            stop();
                        }
                    }
                    Stage::Ready if away => close(None),
                    _ => {}
                }
            }
        });
    }
    // A call needs the camera.
    effect(move || {
        if call::busy() {
            close(None);
        }
    });
    call::keep_awake(true);
    cleanup(|| call::keep_awake(false));
    on_back_press(move || {
        close(None);
        true
    });

    let act = move || match stage.get_untracked() {
        Stage::Ready => ask(Ask::Start),
        Stage::Recording => {
            sending.set(true);
            // To the moment of the press.
            elapsed.set((unix_ms() - begun.get_untracked()) / 1000.0);
            stop();
        }
        Stage::Ending => sending.set(true),
        Stage::Recorded => deliver(),
        Stage::Opening => {}
    };
    let flip = {
        let hear = hear.clone();
        move || camera::ask(page, &hear, Ask::Flip)
    };
    let words = move || match stage.get() {
        Stage::Opening => tr!("Đang mở camera…").to_owned(),
        Stage::Ready => tr!("Chạm nút đỏ để quay, tối đa 1 phút").to_owned(),
        Stage::Ending if sending.get() => tr!("Đang gửi…").to_owned(),
        _ => format!("{} / {}", ui::clock(elapsed.get()), ui::clock(MAX)),
    };
    let turns = move || matches!(stage.get(), Stage::Ready | Stage::Recording);
    view()
        .absolute()
        .inset_0()
        .bg(rgb(DARK))
        .p_safe_area()
        .items_center()
        .justify_center()
        .child(camera::picture(page, hear))
        .child(text(words).text_size(px(16.0)).text_color(rgb(WHITE)).pt(px(24.0)).pb(px(32.0)))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(36.0))
                .child(side(icons::X, tr!("Hủy"), move || close(None)))
                .child(
                    dynamic(move || {
                        let act = act.clone();
                        let (icon, label, shade) = match stage.get() {
                            Stage::Opening | Stage::Ready => (icons::RECORD_FILL, tr!("Bắt đầu quay"), RED),
                            _ => (icons::PAPER_PLANE_RIGHT_FILL, tr!("Gửi video tròn"), 0x000f_766e),
                        };
                        disc(icon, label, 76.0, shade, act).into_element()
                    }),
                )
                .child(
                    view()
                        .style_when(move || !turns(), |s| s.opacity(0.4))
                        .child(side(icons::CAMERA_ROTATE_FILL, tr!("Đổi camera"), move || {
                            if untracked(turns) {
                                flip();
                            }
                        })),
                ),
        )
}

fn side(icon: &'static str, label: &'static str, on_press: impl Fn() + 'static) -> impl IntoElement {
    disc(icon, label, 56.0, 0x0033_4f4c, on_press)
}

fn disc(icon: &'static str, label: &'static str, size: f32, shade: u32, on_press: impl Fn() + 'static) -> impl IntoElement {
    button()
        .on_press(on_press)
        .accessibility_label(label)
        .size(px(size))
        .rounded(px(size / 2.0))
        .items_center()
        .justify_center()
        .bg(rgb(shade))
        .active(|s| s.opacity(0.6))
        .child(ui::icon(icon, size * 0.45).text_color(rgb(WHITE)))
}
