//! The devices the account is signed in on, and signing them out.

use nsh_base::theme;
use nsh_core::{element::NavPage, prelude::*};

use crate::{
    icons, session,
    supabase::{
        ApiError,
        sessions::{self, Device},
    },
    ui,
};

#[derive(Clone, Copy)]
struct Page {
    /// `None` until loaded.
    devices: Signal<Option<Vec<Device>>>,
    busy: Signal<bool>,
    error: Signal<Option<&'static str>>,
    done: Signal<bool>,
}

impl Page {
    async fn refresh(self) -> Result<(), ApiError> {
        let devices = sessions::list(&session::token().await?).await?;
        let _ = self.devices.try_set(Some(devices));
        Ok(())
    }

    fn load(self) {
        ui::attempt(self.busy, self.error, self.refresh());
    }

    /// Signs out one device, or all others.
    fn end(self, id: Option<String>, question: String) {
        self.done.set(false);
        ui::attempt(self.busy, self.error, async move {
            if !ui::confirm(&question, tr!("Đăng xuất")).await {
                return Ok(());
            }
            sessions::end(&session::token().await?, id.as_deref()).await?;
            let _ = self.done.try_set(true);
            self.refresh().await
        });
    }

    fn others(self) -> Vec<Device> {
        self.devices
            .with(|devices| devices.iter().flatten().filter(|device| !device.current).cloned().collect())
    }
}

pub(crate) fn devices() -> NavPage {
    let page = Page {
        devices: signal(None),
        busy: signal(false),
        error: signal(None),
        done: signal(false),
    };
    page.load();
    let this = move || {
        page.devices.with(|devices| devices.iter().flatten().find(|device| device.current).cloned())
    };
    let loaded = move || page.devices.with(Option::is_some);

    ui::titled_page(tr!("Thiết bị đăng nhập")).child(
        ui::grouped_body(
            view()
                .child(ui::error_line(page.error))
                .child(when(
                    move || !loaded() && page.error.get().is_some(),
                    move || ui::text_button(tr!("Thử lại"), move || page.load()),
                ))
                .child(when(
                    move || !loaded() && page.error.get().is_none(),
                    || ui::hint(tr!("Đang tải…")),
                ))
                .child(each(
                    move || this().into_iter().collect::<Vec<_>>(),
                    |device: &Device| device.id.clone(),
                    |device, _| {
                        view()
                            .child(ui::section(tr!("Thiết bị này")))
                            .child(ui::card().px_4().py_1().mt_2().child(row(&device.get_untracked())))
                    },
                ))
                .child(when(
                    move || !page.others().is_empty(),
                    move || {
                        view()
                            .child(ui::section(tr!("Thiết bị khác")))
                            .child(ui::card().px_4().py_1().mt_2().child(each(
                                move || page.others(),
                                |device: &Device| device.id.clone(),
                                move |device, _| other(&device.get_untracked(), page),
                            )))
                            .child(view().pt_4().child(ui::danger_button(
                                tr!("Đăng xuất mọi thiết bị khác"),
                                move || !page.busy.get(),
                                move || {
                                    page.end(None, tr!("Đăng xuất Wave trên mọi thiết bị khác?").to_owned());
                                },
                            )))
                    },
                ))
                .child(when(
                    move || loaded() && page.others().is_empty(),
                    || ui::hint(tr!("Tài khoản không đăng nhập ở thiết bị nào khác.")),
                ))
                .child(when(page.done, || {
                    ui::hint(
                        tr!("Đã đăng xuất. Nếu app đang mở ở đó, nó sẽ thoát trong khoảng một phút."),
                    )
                }))
                .child(when(
                    move || !page.others().is_empty(),
                    || ui::hint(tr!("Thấy thiết bị lạ? Đăng xuất nó, rồi đổi mật khẩu.")),
                )),
        ),
    )
}

fn name(device: &Device) -> String {
    device.name.clone().unwrap_or_else(|| tr!("Thiết bị không rõ").to_owned())
}

fn row(device: &Device) -> View {
    let used = if device.current {
        tr!("Đang dùng").to_owned()
    } else {
        tr!("Dùng gần nhất: {0}", ui::moment(&device.last_at))
    };
    let sign = view()
        .size(px(44.0))
        .flex_shrink_0()
        .rounded(px(12.0))
        .items_center()
        .justify_center()
        .bg(move || theme().accent)
        .child(ui::icon(icons::DEVICES_FILL, 23.0).text_color(move || theme().primary));
    view().flex_row().items_center().gap_3().py_2().child(sign).child(
        view()
            .flex_1()
            .min_w(px(0.0))
            .child(
                text(name(device))
                    .number_of_lines(1)
                    .text_size(px(16.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || theme().foreground),
            )
            .child(ui::hint(used))
            .child(ui::hint(tr!("Đăng nhập: {0}", ui::moment(&device.created_at)))),
    )
}

fn other(device: &Device, page: Page) -> View {
    let (id, name) = (device.id.clone(), name(device));
    row(device).child(ui::text_button(tr!("Đăng xuất"), move || {
        page.end(Some(id.clone()), tr!("Đăng xuất Wave trên {name}?", name));
    }))
}
