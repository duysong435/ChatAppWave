//! People nearby, who are looking around as the user is.

use std::time::Duration;

use nsh_core::{element::NavPage, prelude::*, time::unix_ms};

use super::{Actions, contacts::settings_button, found_row, people_card};
use crate::{
    language,
    nearby::{self, Refused},
    people, session,
    supabase::nearby::{self as server, Near},
    ui,
};

/// How long the server shows whoever looked around.
const SHOWN_MS: f64 = 3_600_000.0;

fn distance(km: u32) -> String {
    // The server tells no closer than this.
    if km <= 2 { tr!("trong khoảng 2 km").to_owned() } else { tr!("cách khoảng {km} km", km) }
}

pub(crate) fn nearby() -> NavPage {
    let found = signal(Vec::<Near>::new());
    // Until when others see the user, by this device's clock.
    let until = signal(None::<f64>);
    let now = signal(unix_ms());
    let refused = signal(None::<Refused>);
    let error = signal(None::<&'static str>);
    let actions = Actions { busy: signal(false), error };

    let show = move |list: Vec<Near>, left_ms: f64| {
        people::learn_pictures(list.iter().map(|n| (n.profile.id.clone(), n.profile.avatar_path.clone())));
        let at = unix_ms();
        let _ = now.try_set(at);
        let _ = found.try_set(list);
        let _ = until.try_set(Some(at + left_ms));
    };
    // Still seen from an earlier look: the user must know, and can hide.
    ui::attempt(actions.busy, error, async move {
        let token = session::token().await?;
        if let Some(left) = server::left(&token).await? {
            show(server::people(&token).await?, f64::from(left) * 1000.0);
        }
        Ok(())
    });
    spawn(async move {
        loop {
            timer(Duration::from_secs(20)).await;
            now.set(unix_ms());
            if until.get_untracked().is_some_and(|until| until <= unix_ms()) {
                until.set(None);
            }
        }
    });

    let look = move || {
        refused.set(None);
        ui::attempt(actions.busy, error, async move {
            let place = match nearby::find().await {
                Ok(place) => place,
                Err(why) => {
                    let _ = refused.try_set(Some(why));
                    return Ok(());
                }
            };
            show(server::look(&session::token().await?, place.lat, place.lon).await?, SHOWN_MS);
            Ok(())
        });
    };
    let hide = move || {
        ui::attempt(actions.busy, error, async move {
            server::leave(&session::token().await?).await?;
            let _ = until.try_set(None);
            Ok(())
        });
    };

    ui::titled_page(tr!("Tìm quanh đây")).child(ui::scroll_body(
        view()
            .gap_3()
            .child(ui::error_line(error))
            .child(when(
                move || refused.get().is_some(),
                move || {
                    ui::hint(move || match refused.get() {
                        Some(Refused::Off) => tr!("Vị trí trên máy đang tắt. Bật lên rồi thử lại."),
                        Some(Refused::Failed) => tr!("Máy chưa biết đang ở đâu. Thử lại sau ít phút."),
                        _ => tr!("Bạn chưa cho phép dùng vị trí."),
                    })
                },
            ))
            .child(when(move || refused.get() == Some(Refused::ForGood), settings_button))
            .child(
                when(
                    move || until.get().is_some(),
                    move || {
                        view()
                            .gap_3()
                            .child(ui::hint(move || {
                                let left = until.get().unwrap_or_default() - now.get();
                                tr!("Người quanh đây còn thấy bạn trong {0} phút.", (left / 60_000.0).ceil().max(1.0))
                            }))
                            .child(
                                view()
                                    .flex_row()
                                    .gap_2()
                                    .child(ui::pill_button(tr!("Tìm lại"), true, look))
                                    .child(ui::pill_button(tr!("Ẩn tôi"), false, hide)),
                            )
                            .child(when(
                                move || actions.busy.get(),
                                || ui::hint(tr!("Đang tải…")),
                            ))
                            .child(
                                when(
                                    move || found.with(Vec::is_empty),
                                    || {
                                        ui::hint(
                                            tr!("Chưa có ai trong 20 km. Người khác chỉ hiện ra khi họ cũng đang tìm quanh đây."),
                                        )
                                    },
                                )
                                .otherwise(move || {
                                    people_card().child(each(
                                        move || found.get(),
                                        |near: &Near| (near.profile.id.clone(), near.km),
                                        move |near, _| {
                                            let near = near.get_untracked();
                                            found_row(near.profile, Some(distance(near.km)), actions)
                                        },
                                    ))
                                }),
                            )
                    },
                )
                .otherwise(move || {
                    view()
                        .gap_3()
                        .child(ui::hint(
                            tr!("Xem ai trong 20 km cũng đang tìm bạn. Khi bạn tìm, họ thấy tên, ảnh và khoảng cách ước chừng của bạn trong 1 giờ. Bạn ẩn đi lúc nào cũng được."),
                        ))
                        .child(ui::hint(
                            tr!("Wave chỉ gửi vị trí gần đúng, lệch khoảng 1 km, và xóa sau 1 giờ. Không ai thấy vị trí của bạn trên bản đồ."),
                        ))
                        .child(ui::primary_button(
                            move || if actions.busy.get() { tr!("Đang tìm…") } else { language::either("Tìm quanh đây", "Search nearby") },
                            move || !actions.busy.get(),
                            look,
                        ))
                }),
            ),
    ))
}
