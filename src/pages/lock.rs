//! The app's lock: what covers the app while it is locked, and its settings.

use std::time::Duration;

use nsh_base::{button, theme};
use nsh_core::{element::NavPage, platform::Lifecycle, prelude::*};

use crate::{call, icons, lock, push, secret, session, ui};

const BEFORE_ASKING: Duration = Duration::from_millis(500);

/// Over all pages while the app is locked; the pages below stay as they were.
pub(crate) fn lock_screen() -> impl IntoElement {
    when(lock::locked, || {
        // Back does not reach the pages below.
        on_back_press(|| true);
        let (pin, note, busy) = (signal(String::new()), signal(String::new()), signal(false));
        let asking = signal(false);
        // Asking takes the app out of sight, which ends what the effect below began:
        // the answer is awaited by this page.
        let owner = Owner::current();
        let ask = move || {
            if !asking.get_untracked() {
                asking.set(true);
                owner.run(|| {
                    spawn(async move {
                        lock::ask_device().await;
                        let _ = asking.try_set(false);
                    });
                });
            }
        };
        // Once, when the user sees the lock; then when they press the button.
        // Not over a call, which covers the lock: the press that answered one
        // comes a moment after the app is in front.
        let asked = signal(false);
        let sees = computed(|| lifecycle() == Lifecycle::Active && !call::busy());
        effect(move || {
            if sees.get() && !asked.get_untracked() {
                spawn(async move {
                    timer(BEFORE_ASKING).await;
                    asked.set(true);
                    ask();
                });
            }
        });
        let entered = move |entered: String| {
            busy.set(true);
            spawn(async move {
                let answer = lock::unlock(entered).await;
                // Opened, this page is gone.
                let _ = busy.try_set(false);
                let _ = pin.try_set(String::new());
                if let Err(refused) = answer {
                    let _ = note.try_set(refused.message());
                }
            });
        };
        overlay().absolute().inset_0().child(
            view()
                .flex_1()
                .p_safe_area()
                .items_center()
                .justify_center()
                .gap_4()
                .bg(move || theme().background)
                .child(ui::icon(icons::LOCK_FILL, 36.0).text_color(move || theme().primary))
                .child(pad(tr!("Nhập mã PIN"), pin, note, busy, entered))
                .child(when(lock::by_device, move || ui::text_button(tr!("Dùng vân tay hoặc khóa máy"), ask)))
                .child(ui::text_button(tr!("Quên mã PIN?"), forgotten)),
        )
    })
}

fn forgotten() {
    spawn(async {
        let title = if untracked(secret::has_keys) {
            tr!("Quên mã PIN? Bạn sẽ bị đăng xuất và phải đăng nhập lại bằng mật khẩu. Tin chưa gửi được sẽ mất, và trò chuyện bí mật chỉ mở lại được bằng mã khôi phục.")
        } else {
            tr!("Quên mã PIN? Bạn sẽ bị đăng xuất và phải đăng nhập lại bằng mật khẩu. Tin chưa gửi được sẽ mất.")
        };
        if ui::confirm(title, tr!("Đăng xuất")).await {
            session::end();
        }
    });
}

/// Keys of its own, so that no keyboard learns the PIN.
pub(super) fn pad(
    title: impl IntoReactive<SharedString>,
    pin: Signal<String>,
    note: Signal<String>,
    busy: Signal<bool>,
    on_full: impl Fn(String) + Clone + 'static,
) -> impl IntoElement {
    let digit = move |digit: char| {
        let on_full = on_full.clone();
        key(digit.to_string(), move || {
            if busy.get_untracked() || pin.with_untracked(String::len) >= lock::LENGTH {
                return;
            }
            note.set(String::new());
            pin.update(|pin| pin.push(digit));
            if pin.with_untracked(String::len) == lock::LENGTH {
                on_full(pin.get_untracked());
            }
        })
        .into_element()
    };
    let row = |keys: Vec<AnyElement>| view().flex_row().gap(px(22.0)).children(keys);
    let dots = (0..lock::LENGTH).map(|at| {
        view()
            .size(px(13.0))
            .rounded(px(7.0))
            .bg(move || if pin.with(String::len) > at { theme().primary } else { theme().muted })
            .into_element()
    });
    view()
        .items_center()
        .gap_4()
        .child(text(title).text_size(px(20.0)).font_weight(FontWeight::SEMIBOLD).text_color(move || theme().foreground))
        .child(
            view()
                .flex_row()
                .gap_3()
                .label(move || SharedString::from(tr!("Đã nhập {0} trên {1} số", pin.with(String::len), lock::LENGTH)))
                .children(dots.collect::<Vec<_>>()),
        )
        .child(
            text(move || note.get())
                .text_sm()
                .text_center()
                .min_h(px(20.0))
                .text_color(move || theme().destructive),
        )
        .child(row("123".chars().map(digit.clone()).collect()))
        .child(row("456".chars().map(digit.clone()).collect()))
        .child(row("789".chars().map(digit.clone()).collect()))
        .child(row(vec![
            view().size(px(72.0)).into_element(),
            digit('0'),
            key(tr!("Xóa").to_owned(), move || {
                if !busy.get_untracked() {
                    pin.update(|pin| {
                        pin.pop();
                    });
                }
            })
            .into_element(),
        ]))
}

fn key(label: String, on_press: impl Fn() + 'static) -> impl IntoElement {
    let size = if label.chars().count() == 1 { 28.0 } else { 16.0 };
    button()
        .on_press(on_press)
        .size(px(72.0))
        .rounded(px(36.0))
        .items_center()
        .justify_center()
        .bg(move || theme().muted)
        .active(|s| s.opacity(0.5))
        .child(text(label).text_size(px(size)).text_color(move || theme().foreground))
}

/// What the settings page asks for.
#[derive(Clone, PartialEq)]
enum Step {
    Settings,
    /// The PIN there is, before it is changed (`true`) or taken away.
    Current(bool),
    New,
    /// The new PIN once more.
    Again(String),
}

pub(crate) fn lock_settings() -> NavPage {
    let step = signal(Step::Settings);
    ui::titled_page(tr!("Khóa ứng dụng")).child(ui::grouped_body(
        view().child(dynamic(move || match step.get() {
            Step::Settings => settings(step).into_element(),
            asked => asking(asked, step).into_element(),
        })),
    ))
}

fn settings(step: Signal<Step>) -> impl IntoElement {
    view()
        .gap_3()
        .child(ui::card().px_4().py_1().child(ui::switch_row(tr!("Khóa bằng mã PIN"), lock::on, move |on| {
            step.set(if on { Step::New } else { Step::Current(false) });
        })))
        .child(when(lock::on, move || {
            view()
                .gap_3()
                .child(ui::section(tr!("Khóa sau khi rời ứng dụng")))
                .child(ui::card().p_4().flex_row().flex_wrap().gap_2().children(
                    lock::AFTER
                        .iter()
                        .map(|&(seconds, label)| {
                            ui::chip(tr!(label), move || lock::after() == seconds, move || lock::set_after(seconds)).into_element()
                        })
                        .collect::<Vec<_>>(),
                ))
                .child(lock::device_can().then(|| {
                    ui::card().px_4().py_1().child(ui::switch_row(
                        tr!("Mở bằng vân tay hoặc khóa máy"),
                        lock::by_device,
                        lock::set_by_device,
                    ))
                }))
                .child(ui::text_button(tr!("Đổi mã PIN"), move || step.set(Step::Current(true))))
        }))
        .child(when(lock::on, || ui::hint(tr!("Quên mã PIN thì phải đăng nhập lại."))))
        .child(push::available().then(|| {
            view()
                .gap_2()
                .child(ui::section(tr!("Khi ứng dụng đang đóng hoặc khóa")))
                .child(ui::card().px_4().py_1().child(ui::switch_row(tr!("Ẩn nội dung thông báo"), push::hides, push::set_hides)))
                .child(ui::hint(
                    tr!("Thông báo chỉ ghi \"Bạn có tin nhắn mới\", không ghi ai gửi và gửi gì. Cuộc gọi đến vẫn hiện tên người gọi."),
                ))
        }))
}

fn asking(asked: Step, step: Signal<Step>) -> impl IntoElement {
    let (pin, note, busy) = (signal(String::new()), signal(String::new()), signal(false));
    let title = match asked {
        Step::Current(_) => tr!("Nhập mã PIN hiện tại"),
        Step::Again(_) => tr!("Nhập lại mã PIN mới"),
        _ => tr!("Nhập mã PIN mới"),
    };
    let entered = move |entered: String| {
        let asked = asked.clone();
        busy.set(true);
        spawn(async move {
            let next = match asked {
                Step::Current(change) => match lock::check(entered).await {
                    Ok(()) if change => Ok(Step::New),
                    Ok(()) => {
                        lock::reset();
                        Ok(Step::Settings)
                    }
                    Err(refused) => Err(refused.message()),
                },
                Step::Again(first) if first != entered => Err(tr!("Hai lần nhập không giống nhau.").to_owned()),
                Step::Again(_) if lock::set_pin(entered.clone()).await => Ok(Step::Settings),
                Step::Again(_) => Err(tr!("Không lưu được. Thử lại sau.").to_owned()),
                _ => Ok(Step::Again(entered)),
            };
            let _ = busy.try_set(false);
            let _ = pin.try_set(String::new());
            match next {
                Ok(next) => drop(step.try_set(next)),
                Err(message) => drop(note.try_set(message)),
            }
        });
    };
    view()
        .items_center()
        .gap_4()
        .py_4()
        .child(ui::card().w_full().items_center().py_6().child(pad(title, pin, note, busy, entered)))
        .child(ui::text_button(tr!("Hủy"), move || step.set(Step::Settings)))
}
