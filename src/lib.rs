//! ChatWave: a chat app in Rust on Native Shell, with Supabase as its server.

mod chat;
mod config;
mod nav;
mod pages;
mod people;
mod push;
mod session;
mod supabase;
#[cfg(test)]
mod tests;
mod ui;

use nav::Route;
use nsh_base::{nav_stack, theme};
use nsh_core::{element::desktop::window as app_window, prelude::*};

/// The app's UI set (`nsh.json` `"rust"`).
#[native_module("chatwave/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

/// The root: the sign-in page, or the signed-in app.
#[component]
pub fn App() -> impl IntoElement {
    session::restore();
    session::run_farewells();
    let content = || {
        let body = if config::configured() {
            when(session::signed_in, || signed_in().flex_1())
                .otherwise(pages::auth)
                .into_element()
        } else {
            not_configured().into_element()
        };
        view()
            .flex_1()
            .bg(move || theme().background)
            .text_color(move || theme().foreground)
            .child(body)
    };
    app_window().id("main").content(content)
}

/// Owns the token refresh and the connection: both end at sign-out.
#[component]
fn SignedIn() -> impl IntoElement {
    session::keep_fresh();
    chat::run();
    push::run();
    nav_stack().flex_1().child(pages::chats()).child(each(
        nav::routes,
        Route::key,
        |route, depth| {
            let page = match route.get_untracked() {
                Route::Friends => pages::friends(),
                Route::Account => pages::account(),
                Route::Security => pages::security(),
                Route::PickFriends(group) => pages::pick_friends(group),
                Route::Room(conversation) => pages::room(conversation),
                Route::Details(conversation) => pages::details(conversation),
            };
            page.on_dismiss(move || nav::truncate(depth.get_untracked()))
        },
    ))
}

fn not_configured() -> impl IntoElement {
    view().flex_1().p_safe_area().items_center().justify_center().child(
        view().p_6().gap_2().child(text("Chưa cấu hình Supabase").text_lg()).child(ui::hint(
            "Chép .env.example thành .env, điền URL và publishable key, rồi build lại.",
        )),
    )
}
