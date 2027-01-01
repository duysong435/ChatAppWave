//! Friends among the people in the phone's address book.

use std::collections::HashMap;

use nsh_core::{element::NavPage, mobile::open_app_settings, prelude::*};

use super::{Actions, found_row, people_card};
use crate::{
    contacts::{self, Refused},
    people, phone, session,
    supabase::{
        ApiError,
        phones::{self, Match},
    },
    ui,
};

/// Somebody found, and what the address book calls them.
type Found = (Match, String);

async fn search(refused: Signal<Option<Refused>>) -> Result<Option<Vec<Found>>, ApiError> {
    let book = match contacts::read().await {
        Ok(book) => book,
        Err(why) => {
            let _ = refused.try_set(Some(why));
            return Ok(None);
        }
    };
    // By number: the same one may be written twice.
    let names: HashMap<String, String> = book
        .into_iter()
        .filter_map(|contact| Some((phone::normalize(&contact.phone)?, contact.name)))
        .collect();
    let numbers: Vec<String> = names.keys().cloned().collect();
    let found = phones::find(&session::token().await?, &numbers).await?;
    people::learn_pictures(found.iter().map(|m| (m.profile.id.clone(), m.profile.avatar_path.clone())));
    Ok(Some(
        found
            .into_iter()
            .map(|found| {
                let name = names.get(&found.phone).cloned().unwrap_or_default();
                (found, name)
            })
            .collect(),
    ))
}

/// To the page of the system's settings that allows what was refused for good.
pub(in crate::pages) fn settings_button() -> impl IntoElement {
    ui::text_button(tr!("Mở cài đặt máy"), || {
        spawn(async {
            if !matches!(open_app_settings().await, Ok(true)) {
                log::warn!("the system's settings did not open");
            }
        });
    })
}

pub(crate) fn from_contacts() -> NavPage {
    let found = signal(None::<Vec<Found>>);
    let refused = signal(None::<Refused>);
    let error = signal(None::<&'static str>);
    let actions = Actions { busy: signal(false), error };
    let start = move || {
        refused.set(None);
        ui::attempt(actions.busy, error, async move {
            if let Some(list) = search(refused).await? {
                let _ = found.try_set(Some(list));
            }
            Ok(())
        });
    };
    if contacts::allowed() {
        start();
    }

    ui::titled_page(tr!("Tìm từ danh bạ")).child(ui::scroll_body(
        view()
            .child(ui::error_line(error))
            .child(when(
                move || refused.get().is_some(),
                move || {
                    ui::hint(move || match refused.get() {
                        Some(Refused::Failed) => tr!("Không đọc được danh bạ."),
                        _ => tr!("Bạn chưa cho phép đọc danh bạ."),
                    })
                },
            ))
            .child(when(
                move || refused.get() == Some(Refused::ForGood),
                settings_button,
            ))
            .child(
                when(
                    move || found.with(Option::is_some),
                    move || {
                        view()
                            .gap_3()
                            .child(when(
                                move || found.with(|f| f.as_ref().is_some_and(Vec::is_empty)),
                                || {
                                    ui::hint(
                                        tr!("Chưa có ai trong danh bạ thêm số vào Wave."),
                                    )
                                },
                            ))
                            .child(when(
                                move || found.with(|f| f.as_ref().is_some_and(|f| !f.is_empty())),
                                || {
                                    ui::hint(
                                        tr!("Số điện thoại chưa được xác minh. Hãy chắc đó đúng là người bạn quen."),
                                    )
                                },
                            ))
                            .child(when(
                                move || found.with(|f| f.as_ref().is_some_and(|f| !f.is_empty())),
                                move || people_card().child(each(
                                    move || found.get().unwrap_or_default(),
                                    |(found, _): &Found| found.profile.id.clone(),
                                    move |found, _| {
                                        let (found, name) = found.get_untracked();
                                        let note = tr!("danh bạ: {name}", name);
                                        found_row(found.profile, Some(note), actions)
                                    },
                                )),
                            ))
                    },
                )
                .otherwise(move || {
                    view()
                        .gap_3()
                        .child(ui::hint(
                            tr!("Wave gửi các số điện thoại trong danh bạ lên máy chủ để tìm ai đang dùng ứng dụng. Tên trong danh bạ không được gửi, và máy chủ không lưu các số này."),
                        ))
                        .child(ui::primary_button(
                            move || if actions.busy.get() { tr!("Đang tìm…") } else { tr!("Tìm trong danh bạ") },
                            move || !actions.busy.get(),
                            start,
                        ))
                }),
            ),
    ))
}
