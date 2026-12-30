//! The notification of a friend request.

use nsh_core::prelude::*;

use super::*;
use crate::push::{self, Pressed};

/// The app, and what presses a notification: only Android has them.
#[component]
fn WithNotification() -> impl IntoElement {
    let pressed = || {
        spawn(push::open(Pressed::FriendRequest));
    };
    let button = crate::ui::pill_button("Thông báo", true, pressed);
    view().flex_1().child(crate::app()).child(view().absolute().top(px(300.0)).left_0().child(button))
}

#[test]
fn a_pressed_request_opens_the_friends_over_any_page() -> Result<(), String> {
    let routes = [LIST, FRIENDS, READ, HISTORY].map(|(route, status, body)| on_server(route, answer(status, body)));
    let mut config = EngineConfig {
        network: Some(Arc::new(StubNetwork::new(routes))),
        storage: Some(MemoryStorage::new([("session".to_owned(), SESSION.to_owned())])),
        ..EngineConfig::new(Root::of::<WithNotification>())
    };
    config.environment.os = Os::Android;
    let mut app = Headless::start(config).unwrap();
    app.wait_for("Lan")?;
    app.press("Lan")?;
    app.wait_for("Khỏe không?")?;
    app.press("role:button[Thông báo]")?;
    app.wait_for("role:button[Đồng ý]")?;
    app.wait_for_gone("Khỏe không?", SOON)?;

    // The user may leave the tab, and be led there again.
    open_tab(&mut app, CHATS)?;
    app.wait_for_gone("role:button[Đồng ý]", SOON)?;
    app.press("role:button[Thông báo]")?;
    app.wait_for("role:button[Đồng ý]")
}
