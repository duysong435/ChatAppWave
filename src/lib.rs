//! Wave: a chat app in Rust on Native Shell, with Supabase as its server.

mod about;
mod appearance;
mod birthdays;
mod call;
mod chat;
mod config;
mod contacts;
mod devices;
mod export;
mod gallery;
mod google;
mod hidden;
mod icons;
mod invite;
mod labels;
mod lock;
mod look;
mod media;
mod moments;
mod nav;
mod nearby;
mod pages;
mod people;
mod phone;
mod posts;
mod preview;
mod push;
mod quick;
mod quiet;
mod report;
mod session;
mod stars;
mod stickers;
mod share;
mod sounds;
mod supabase;
#[cfg(test)]
mod tests;
mod ui;
mod wallpaper;

use nav::Route;
use nsh_base::{nav_stack, theme};
use nsh_core::{element::desktop::window as app_window, prelude::*};

/// The app's UI set (`nsh.json` `"rust"`).
#[native_module("chatwave/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
    registry.assets(assets!());
}

/// The root: the sign-in page, or the signed-in app.
#[component]
pub fn App() -> impl IntoElement {
    appearance::restore();
    session::restore();
    lock::restore();
    session::run_farewells();
    invite::run();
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
    people::follow();
    quiet::follow();
    hidden::run();
    preview::run();
    stickers::pictures::run();
    gallery::run();
    push::run();
    devices::run();
    call::run();
    share::run();
    lock::run();
    // Covered is not enough: a screen reader would still read the pages.
    let pages = view().flex_1().style_when(lock::locked, |s| s.invisible()).child(pages_stack());
    view().flex_1().child(pages).child(pages::lock_screen()).child(call::screen())
}

fn pages_stack() -> impl IntoElement {
    nav_stack().flex_1().child(pages::home()).child(each(
        nav::routes,
        Route::key,
        |route, depth| {
            let page = match route.get_untracked() {
                Route::Profile => pages::profile(),
                Route::Security => pages::security(),
                Route::TwoStep => pages::two_step(),
                Route::Blocked => pages::blocked(),
                Route::Block => pages::block(),
                Route::Strangers => pages::strangers(),
                Route::Contacts => pages::from_contacts(),
                Route::Nearby => pages::nearby(),
                Route::Theme => pages::theme_choice(),
                Route::Sounds(conversation) => pages::sound_choice(conversation),
                Route::Devices => pages::devices(),
                Route::Hidden(goal) => pages::hidden_chats(goal),
                Route::HideFirst(conversation) => pages::hide_first(conversation),
                Route::SendPlace(conversation) => pages::send_place(conversation),
                Route::SendPerson(conversation) => pages::send_person(conversation),
                Route::Starred => pages::starred(),
                Route::GroupLog(id) => pages::group_log(id),
                Route::MemberTag(group, user) => pages::member_tag(group, user),
                Route::Moments(user) => pages::moments(user),
                Route::MomentViewers(id) => pages::viewers(id),
                Route::WriteMoment => pages::write_moment(),
                Route::Kept => pages::kept(),
                Route::Birthday => pages::birthday(),
                Route::QuickMessages => pages::quick_messages(),
                Route::QuickMessage(name) => pages::quick_message(name),
                Route::Labels(conversation) => pages::labels(conversation),
                Route::Label(id, first) => pages::label(id, first),
                Route::Lock => pages::lock_settings(),
                Route::Search(conversation) => pages::search(conversation),
                Route::Picture(message) => pages::picture(message),
                Route::Video(message) => pages::video(message),
                Route::Forward(conversation, message) => pages::forward(&conversation, &message),
                Route::Share => pages::shared(),
                Route::NewPoll(conversation) => pages::new_poll(conversation),
                Route::NewSticker => pages::new_sticker(),
                Route::StickerStore => pages::sticker_store(),
                Route::StickerPack(pack) => pages::sticker_pack(pack),
                Route::NewPack => pages::new_pack(),
                Route::Schedule(conversation, text) => pages::schedule(conversation, text),
                Route::PickFriends(group) => pages::pick_friends(group),
                Route::Room(conversation) => pages::room(conversation),
                Route::Invite(group) => pages::invite(group),
                Route::Join(code) => pages::join(code),
                Route::MyCode => pages::my_code(),
                Route::Person(username) => pages::person(username),
                Route::Wall(user) => pages::wall(user),
                Route::Post(id) => pages::post(id),
                Route::WritePost(editing) => pages::write_post(editing),
                Route::Readers(conversation, message) => pages::readers(conversation, &message),
                Route::Pins(conversation) => pages::pins(conversation),
                Route::Reacted(conversation, message) => pages::reacted(conversation, message),
                Route::Once(conversation, message) => pages::once(conversation, message),
                Route::Voters(conversation, message) => pages::voters(conversation, message),
                Route::Details(conversation) => pages::details(conversation),
                Route::Files(conversation, kind) => pages::files(conversation, kind),
                Route::Look(conversation) => pages::look(conversation),
                Route::Wallpaper(conversation) => pages::wallpaper(conversation),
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
