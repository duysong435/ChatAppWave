//! Wave: a chat app in Rust on Native Shell, with Supabase as its server.

// First: all others use its `tr!`.
#[macro_use]
mod language;

mod about;
mod appearance;
mod birthdays;
mod call;
mod chat;
mod chat_head;
mod config;
mod contacts;
mod devices;
mod export;
mod fonts;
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
mod permit;
mod phone;
mod posts;
mod preview;
mod push;
mod quick;
mod quiet;
mod report;
mod secret;
mod session;
mod snaps;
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

/// The root: the app, or one conversation of it in a bubble.
#[component]
pub fn App() -> impl IntoElement {
    let content = || {
        let known = signal(None::<Option<String>>);
        match chat_head::asked() {
            Some(asked) => drop(spawn(async move { known.set(Some(asked.await)) })),
            None => known.set(Some(None)),
        }
        view()
            .flex_1()
            .bg(move || theme().background)
            .text_color(move || theme().foreground)
            .child(when(move || known.with(Option::is_some), move || copy(known.get_untracked().flatten())))
    };
    app_window().id("main").content(content)
}

/// One of the copies of the app that may run: that of the bubble of this
/// conversation, or the app itself.
fn copy(conversation: Option<String>) -> View {
    chat_head::be(conversation);
    language::restore();
    appearance::restore();
    session::restore();
    lock::restore();
    if !chat_head::here() {
        session::run_farewells();
        invite::run();
    }
    let body = if !config::configured() {
        not_configured().into_element()
    } else if chat_head::here() {
        // One that was left open as the user signed out.
        let signed_out = || view().p_6().child(ui::hint(tr!("Mở Wave để đăng nhập.")));
        when(session::signed_in, || signed_in().flex_1()).otherwise(signed_out).into_element()
    } else {
        when(session::signed_in, || signed_in().flex_1()).otherwise(|| in_language(pages::auth)).into_element()
    };
    view().flex_1().child(body)
}

/// Owns the token refresh and the connection: both end at sign-out. A bubble
/// leaves to the app what the device needs only once.
#[component]
fn SignedIn() -> impl IntoElement {
    let whole = !chat_head::here();
    pages::first_tab();
    session::follow();
    session::keep_fresh();
    chat::run();
    people::follow();
    quiet::follow();
    hidden::run();
    preview::run();
    stickers::pictures::run();
    gallery::run();
    devices::run();
    lock::run();
    call::prepare();
    if whole {
        push::run();
        call::run();
        share::run();
        snaps::run();
        chat_head::follow();
    }
    // One of a chat that was hidden meanwhile shows nothing, and goes.
    let is_hidden = computed(|| chat_head::of().is_some_and(|id| hidden::has(&id)));
    effect(move || {
        if is_hidden.get() {
            chat_head::end();
        }
    });
    // Covered is not enough: a screen reader would still read the pages.
    let covered = move || lock::locked() || is_hidden.get();
    let pages = move || view().flex_1().style_when(covered, |s| s.invisible()).child(pages_stack()).child(whole.then(pages::leaving_snaps));
    // A call goes on in the words it began with: its page holds the connection.
    view()
        .flex_1()
        .child(in_language(move || view().flex_1().child(pages()).child(pages::lock_screen())))
        .child(whole.then(call::screen))
}

/// Made again when the language changes: texts do not change by themselves.
fn in_language<E: IntoElement>(content: impl Fn() -> E + 'static) -> impl IntoElement {
    dynamic(move || {
        language::shows();
        untracked(&content).into_element()
    })
}

fn pages_stack() -> impl IntoElement {
    let first = match chat_head::of() {
        Some(conversation) => pages::room(conversation),
        None => pages::home(),
    };
    nav_stack().flex_1().child(first).child(each(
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
                Route::Language => pages::language_choice(),
                Route::Sounds(conversation) => pages::sound_choice(conversation),
                Route::Devices => pages::devices(),
                Route::Hidden(goal) => pages::hidden_chats(goal),
                Route::HideFirst(conversation) => pages::hide_first(conversation),
                Route::SendPlace(conversation) => pages::send_place(conversation),
                Route::SendPerson(conversation) => pages::send_person(conversation),
                Route::Starred => pages::starred(),
                Route::GroupLog(id) => pages::group_log(id),
                Route::Members(id) => pages::members(id),
                Route::MemberTag(group, user) => pages::member_tag(group, user),
                Route::Moments(user) => pages::moments(user),
                Route::MomentViewers(id) => pages::viewers(id),
                Route::Snaps => pages::snaps(),
                Route::TakeSnap => pages::take_snap(),
                Route::SnapViewers(id) => pages::snap_viewers(id),
                Route::WriteMoment => pages::write_moment(),
                Route::Kept => pages::kept(),
                Route::Birthday => pages::birthday(),
                Route::QuickMessages => pages::quick_messages(),
                Route::QuickMessage(name) => pages::quick_message(name),
                Route::Labels(conversation) => pages::labels(conversation),
                Route::Label(id, first) => pages::label(id, first),
                Route::Lock => pages::lock_settings(),
                Route::Secret => pages::secret_chats(),
                Route::SafetyCode(conversation) => pages::safety_code(conversation),
                Route::Search(conversation) => pages::search(conversation),
                Route::Picture(picture, from) => pages::picture(picture, from),
                Route::EditPicture(picture, to) => pages::edit_picture(picture, to),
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
