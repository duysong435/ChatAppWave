//! Choosing what messages and calls sound like: in all conversations, or in
//! one of them.

use nsh_base::{button, radio, radio_group, theme};
use nsh_core::{element::NavPage, prelude::*};

use crate::{
    icons,
    sounds::{self, Choice, Kind, Playing},
    ui,
};

pub(crate) fn sound_choice(conversation: Option<String>) -> NavPage {
    let of = conversation.map(SharedString::from);
    let apart = of.is_some();
    // Only the last one chosen plays, and none once the page is closed.
    let playing = signal(None::<(Kind, String)>);
    // Said under the sounds it is about: the page is longer than the screen.
    let unheard = signal(None::<Kind>);
    let errors = [signal(None::<&'static str>), signal(None)];
    let picking = signal(false);
    effect(move || {
        if let Some((kind, name)) = playing.get() {
            spawn(async move {
                let sound = Playing::try_out(kind, &name);
                unheard.set((!sound.heard).then_some(kind));
                std::future::pending::<()>().await;
            });
        }
    });
    let choose = {
        let of = of.clone();
        move |kind: Kind, choice: Option<Choice>| {
            let done = sounds::choose(kind, of.as_deref(), choice);
            let _ = errors[kind as usize].try_set(done.err());
            if done.is_ok() {
                let _ = playing.try_set(Some((kind, untracked(|| sounds::heard(kind, of.as_deref())).name)));
            }
        }
    };
    let group = move |kind: Kind, title: &'static str| {
        let error = errors[kind as usize];
        // `None`: as in all conversations.
        let choices = {
            let of = of.clone();
            computed(move || {
                let first = of.is_some().then_some(None);
                first.into_iter().chain(sounds::choices(kind, of.as_deref()).into_iter().map(Some)).collect::<Vec<_>>()
            })
        };
        let chosen = {
            let of = of.clone();
            computed(move || sounds::chosen(kind, of.as_deref()))
        };
        let pressed = choose.clone();
        let row = move |choice: Option<Choice>| {
            let label = match &choice {
                Some(choice) => choice.label.clone(),
                None => tr!("Theo cài đặt chung ({0})", untracked(|| sounds::heard(kind, None)).label),
            };
            let is_chosen = {
                let choice = choice.clone();
                computed(move || chosen.with(|chosen| *chosen == choice))
            };
            let pressed = pressed.clone();
            radio()
                .checked(is_chosen)
                .accessibility_label(SharedString::from(label.clone()))
                .on_change(move |_: &bool| pressed(kind, choice.clone()))
                .flex_row()
                .items_center()
                .gap_3()
                .py(px(14.0))
                .child(text(label).flex_1().number_of_lines(1).text_size(px(17.0)).text_color(move || theme().foreground))
                .child(when(
                    move || is_chosen.get(),
                    || {
                        view()
                            .label(tr!("Đang chọn"))
                            .child(ui::icon(icons::CHECK, 22.0).text_color(move || theme().primary))
                    },
                ))
        };
        let rows = each(
            move || choices.get(),
            |choice| choice.as_ref().map(|choice| choice.name.clone()),
            move |choice, _| row(choice.get_untracked()),
        );
        let pick = |label: &'static str, from_file: bool| {
            let choose = choose.clone();
            button()
                .disabled(picking)
                .on_press(move || {
                    let choose = choose.clone();
                    picking.set(true);
                    error.set(None);
                    playing.set(None);
                    spawn(async move {
                        let picked = if from_file {
                            sounds::pick_file(kind).await
                        } else {
                            sounds::pick_ringtone(kind, chosen.get_untracked()).await
                        };
                        let _ = picking.try_set(false);
                        match picked {
                            Ok(Some(choice)) => choose(kind, Some(choice)),
                            Ok(None) => {}
                            Err(problem) => {
                                let _ = error.try_set(Some(problem));
                            }
                        }
                    });
                })
                .flex_row()
                .items_center()
                .gap_3()
                .py(px(14.0))
                .active(|s| s.opacity(0.6))
                .child(text(label).flex_1().text_size(px(17.0)).text_color(move || theme().primary))
                .child(ui::icon(icons::CARET_RIGHT, 16.0).text_color(move || theme().muted_foreground))
        };
        let (ringtone, file) = match kind {
            Kind::Messages => (tr!("Chọn âm báo khác của máy"), tr!("Chọn file nhạc cho tin nhắn")),
            Kind::Calls => (tr!("Chọn nhạc chuông khác của máy"), tr!("Chọn file nhạc cho cuộc gọi")),
        };
        view()
            .gap_2()
            .child(ui::section(title))
            .child(
                ui::card()
                    .px_4()
                    .py_1()
                    .child(radio_group().accessibility_label(title).child(rows))
                    .child(pick(ringtone, false))
                    .child(pick(file, true)),
            )
            .child(ui::error_line(error))
            .child(when(
                move || unheard.get() == Some(kind),
                || {
                    ui::hint(tr!("Máy đang tắt tiếng nên không nghe thử được."))
                        .text_color(move || theme().destructive)
                },
            ))
    };
    let hint = if apart {
        tr!("Chỉ cho cuộc trò chuyện này, trên máy này. Chạm để chọn và nghe thử.")
    } else {
        tr!("Chạm để chọn và nghe thử. Chỉ áp dụng cho máy này.")
    };
    ui::titled_page(tr!("Âm thanh")).child(ui::grouped_body(
        view()
            .child(ui::hint(hint))
            .child(group(Kind::Messages, tr!("Tin nhắn")))
            .child(group(Kind::Calls, tr!("Cuộc gọi đến"))),
    ))
}
