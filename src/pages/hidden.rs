//! The chats behind the PIN: entering it, setting it, and the list of them.

use nsh_base::theme;
use nsh_core::{element::NavPage, prelude::*};

use super::{
    auth::google_button,
    chats::{every, row},
    lock::pad,
};
use crate::{
    chat, google, hidden, icons,
    nav::{self, Route},
    session,
    supabase::auth,
    ui,
};

/// What the page asks for.
#[derive(Clone, PartialEq)]
enum Step {
    Enter,
    List,
    /// Proving who the user is, to set another PIN.
    Prove,
    New,
    /// The new PIN once more.
    Again(String),
}

/// The hidden chats, once the PIN is given. With `goal`: then that one opens.
pub(crate) fn hidden_chats(goal: Option<String>) -> NavPage {
    let step = signal(untracked(|| match (hidden::opened(), hidden::has_pin()) {
        (true, _) => Step::List,
        (_, true) => Step::Enter,
        _ => Step::New,
    }));
    // Locked meanwhile.
    effect(move || {
        if !hidden::opened() && step.get_untracked() == Step::List {
            step.set(Step::Enter);
        }
    });
    let opened = move || match goal.clone() {
        Some(goal) => {
            // At once: between the two there would be nothing hidden open.
            batch(|| {
                nav::close(&Route::Hidden(Some(goal.clone())));
                nav::push(Route::Room(goal));
            });
        }
        None => step.set(Step::List),
    };
    ui::titled_page("Trò chuyện ẩn").child(steps(step, opened))
}

/// Hiding the first chat, which takes a PIN.
pub(crate) fn hide_first(conversation: String) -> NavPage {
    let step = signal(Step::New);
    let done = move || {
        let conversation = conversation.clone();
        let page = Route::HideFirst(conversation.clone());
        spawn(async move {
            match hidden::hide(&conversation, true).await {
                Ok(()) => nav::close(&page),
                Err(error) => log::warn!("the chat is not hidden: {error:?}"),
            }
        });
    };
    ui::titled_page("Ẩn trò chuyện").child(steps(step, done))
}

fn steps(step: Signal<Step>, opened: impl Fn() + Clone + 'static) -> impl IntoElement {
    view().flex_1().bg(move || nsh_base::theme().background).child(dynamic(move || match step.get() {
        Step::List => list_of().into_element(),
        Step::Prove => prove(step).into_element(),
        asked => asking(asked, step, opened.clone()).into_element(),
    }))
}

fn list_of() -> impl IntoElement {
    let problem = signal(None::<&'static str>);
    let shown = computed(|| every().filter(|of| hidden::has(&of.id)).map(|of| of.id).collect::<Vec<_>>());
    list(move || shown.with(Vec::len), move |at| {
        let id = move || shown.with(|shown| shown.get(at.index()).cloned());
        let ends = move || (at.index() == 0, at.index() + 1 == shown.with(Vec::len));
        row(computed(move || chat::conversation(&id()?)), ends, problem)
    })
    .keys(move || shown.get())
    .estimated_item_size(px(75.0))
    .header(view().px_4().child(ui::error_line(problem)))
    .empty(view().p_8().child(
        ui::hint("Chưa ẩn cuộc trò chuyện nào. Nhấn giữ một cuộc trò chuyện rồi chọn \"Ẩn trò chuyện\".").text_center(),
    ))
    .flex_1()
}

fn asking(asked: Step, step: Signal<Step>, opened: impl Fn() + Clone + 'static) -> impl IntoElement {
    let (pin, note, busy) = (signal(String::new()), signal(String::new()), signal(false));
    let enters = asked == Step::Enter;
    let title = match asked {
        Step::Again(_) => "Nhập lại mã PIN mới",
        Step::New => "Đặt mã PIN cho trò chuyện ẩn",
        _ => "Nhập mã PIN",
    };
    let entered = move |entered: String| {
        let (asked, opened) = (asked.clone(), opened.clone());
        busy.set(true);
        spawn(async move {
            let answer = match asked {
                Step::New => {
                    step.set(Step::Again(entered));
                    return;
                }
                Step::Again(first) if first != entered => Err("Hai mã PIN không giống nhau."),
                Step::Again(_) => match hidden::set_pin(&entered).await {
                    Ok(()) => hidden::open(&entered).await.map(drop).map_err(|error| error.message()),
                    Err(error) => Err(error.message()),
                },
                _ => match hidden::open(&entered).await {
                    Ok(true) => Ok(()),
                    Ok(false) => Err("Mã PIN không đúng."),
                    Err(error) => Err(error.message()),
                },
            };
            let _ = busy.try_set(false);
            let _ = pin.try_set(String::new());
            match answer {
                Ok(()) => opened(),
                Err(problem) => {
                    let _ = note.try_set(problem.to_owned());
                }
            }
        });
    };
    view()
        .flex_1()
        .items_center()
        .justify_center()
        .gap_4()
        .p_4()
        .child(ui::icon(icons::EYE_SLASH_FILL, 36.0).text_color(move || theme().primary))
        .child(pad(title, pin, note, busy, entered))
        .child(when(move || enters, move || ui::text_button("Quên mã PIN?", move || step.set(Step::Prove))))
        .child(when(move || !enters, || {
            ui::hint("Mã PIN dùng chung cho mọi trò chuyện ẩn, trên mọi thiết bị của bạn.").text_center()
        }))
}

/// As on the account page: the password, or Google for who has none.
fn prove(step: Signal<Step>) -> impl IntoElement {
    let (busy, error) = (signal(false), signal(None::<&'static str>));
    let password = signal(String::new());
    let has_password = signal(true);
    google::forget();
    spawn(async move {
        if let Ok(token) = session::token().await
            && let Ok(has) = auth::has_password(&token).await
        {
            let _ = has_password.try_set(has);
        }
    });
    google::when_back(busy, error, move |session| async move {
        session::confirm_google(session).await?;
        let _ = step.try_set(Step::New);
        Ok(())
    });
    let by_password = move || {
        dismiss_keyboard();
        ui::attempt(busy, error, async move {
            session::confirm_password(&password.get_untracked()).await?;
            let _ = step.try_set(Step::New);
            Ok(())
        });
    };
    let by_google = move || ui::attempt(busy, error, async { google::ask(None).await });
    ui::scroll_body(
        view()
            .child(ui::hint("Xác nhận đó là bạn để đặt mã PIN mới. Các trò chuyện ẩn vẫn còn nguyên."))
            .child(
                when(has_password, move || {
                    view().gap_3().child(ui::field("Mật khẩu đăng nhập", password).masked(true)).child(ui::primary_button(
                        "Tiếp tục",
                        move || !busy.get() && password.with(|text| !text.is_empty()),
                        by_password,
                    ))
                })
                .otherwise(move || google_button("Xác nhận bằng Google", move || !busy.get(), by_google)),
            )
            .child(ui::error_line(error)),
    )
}
