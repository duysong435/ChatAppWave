//! Sending a place or a person to a conversation.

use nsh_base::{button, theme};
use nsh_core::{element::NavPage, prelude::*};

use super::{account::me, chats::plain, friends::settings_button};
use crate::{
    chat::{self, cards},
    icons,
    nav::{self, Route},
    nearby::{self, Place, Refused},
    people,
    supabase::db::{Person, Relation},
    ui,
};

/// Finds where the device is, and sends it once the user has seen where that is.
pub(crate) fn send_place(conversation: String) -> NavPage {
    let found = signal(None::<Result<Place, Refused>>);
    let look = move || {
        found.set(None);
        spawn(async move {
            let place = nearby::exact().await;
            let _ = found.try_set(Some(place));
        });
    };
    look();
    let error = signal(None::<&'static str>);
    let page = Route::SendPlace(conversation.clone());
    ui::titled_page(tr!("Gửi vị trí")).child(ui::grouped_body(
        view().gap_4().child(dynamic(move || match found.get() {
            None => ui::hint(tr!("Đang tìm vị trí của bạn…")).into_element(),
            Some(Ok(place)) => {
                let (conversation, page) = (conversation.clone(), page.clone());
                view()
                    .gap_4()
                    .child(
                        ui::card()
                            .p_4()
                            .gap_3()
                            .items_center()
                            .child(ui::icon(icons::MAP_PIN_FILL, 48.0).text_color(move || theme().primary))
                            .child(
                                text(tr!("Đã tìm thấy vị trí của bạn"))
                                    .text_size(px(17.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(move || theme().card_foreground),
                            )
                            .child(ui::pill_button(tr!("Xem trên bản đồ"), false, move || {
                                spawn(async move {
                                    if !open_url(cards::map(place)).await {
                                        let _ = error.try_set(Some(tr!("Không mở được bản đồ.")));
                                    }
                                });
                            })),
                    )
                    .child(ui::error_line(error))
                    .child(ui::primary_button(tr!("Gửi vị trí này"), || true, move || {
                        chat::send_place(&conversation, place);
                        nav::close(&page);
                    }))
                    .child(ui::hint(
                        tr!("Chỉ gửi nơi bạn đang ở lúc này, không theo dõi bạn sau đó. Ai trong cuộc trò chuyện cũng xem được."),
                    ))
                    .into_element()
            }
            Some(Err(why)) => view()
                .gap_3()
                .items_start()
                .child(ui::hint(match why {
                    Refused::Off => tr!("Vị trí trên máy đang tắt. Bật lên rồi thử lại."),
                    Refused::Failed => tr!("Máy chưa biết đang ở đâu. Thử lại sau ít phút."),
                    Refused::ByUser | Refused::ForGood => tr!("Bạn chưa cho phép dùng vị trí."),
                }))
                .child(ui::text_button(tr!("Thử lại"), look))
                .child((why == Refused::ForGood).then(settings_button))
                .into_element(),
        })),
    ))
}

/// The user's own card, and those of their friends; a tap sends one.
pub(crate) fn send_person(conversation: String) -> NavPage {
    spawn(async {
        if let Err(error) = me::refresh().await {
            log::warn!("the user's own card: {error:?}");
        }
    });
    let query = signal(String::new());
    let friends = computed(move || {
        let wanted = query.with(|query| plain(query.trim()));
        let mut friends = people::all(Relation::Friend);
        friends.retain(|friend| {
            plain(&friend.profile.display_name).contains(&wanted)
                || people::nickname(&friend.profile.id).is_some_and(|name| plain(&name).contains(&wanted))
        });
        friends
    });
    let send = move |name: &str, username: &str| {
        dismiss_keyboard();
        chat::send_person(&conversation, name, username);
        nav::close(&Route::SendPerson(conversation.clone()));
    };
    let own = send.clone();
    ui::titled_page(tr!("Gửi danh thiếp")).child(ui::scroll_body(
        view()
            .child(when(
                || !me::username().is_empty(),
                move || ui::primary_button(tr!("Gửi danh thiếp của tôi"), || true, {
                    let own = own.clone();
                    move || own(&untracked(me::name), &untracked(me::username))
                }),
            ))
            .child(ui::section(tr!("Bạn bè")))
            .child(ui::search_field(tr!("Tìm bạn bè"), query))
            .child(when(move || friends.with(Vec::is_empty), || ui::hint(tr!("Không có ai."))))
            .child(each(
                move || friends.get(),
                |friend: &Person| friend.profile.id.clone(),
                move |friend, _| {
                    let profile = friend.get_untracked().profile;
                    let send = send.clone();
                    let shown = ui::person_row(&profile, None);
                    button()
                        .accessibility_label(profile.display_name.clone())
                        .active(|s| s.opacity(0.6))
                        // The name they gave themselves: a nickname is the user's own.
                        .on_press(move || send(&profile.display_name, &profile.username))
                        .child(shown)
                },
            )),
    ))
}
