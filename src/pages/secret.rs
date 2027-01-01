//! Secret chats: turning them on, the recovery code that opens them on another
//! device, and the code two people compare to be sure that nobody is between them.

use nsh_base::theme;
use nsh_core::{element::NavPage, prelude::*};

use crate::{
    chat, icons,
    nav::{self, Route},
    secret::{self, Standing},
    supabase::ApiError,
    ui,
};

#[derive(Clone, Copy)]
struct Page {
    /// Whether the code shows.
    shown: Signal<bool>,
    busy: Signal<bool>,
    error: Signal<Option<&'static str>>,
    /// Of the page: its parts change places while work goes on.
    owner: Owner,
}

impl Page {
    fn attempt(self, work: impl Future<Output = Result<(), ApiError>> + 'static) {
        self.owner.run(|| ui::attempt(self.busy, self.error, work));
    }
}

/// Opens the secret chat with a friend, or what has to be done before.
pub(super) async fn open_with(user: &str) -> Result<(), ApiError> {
    match secret::with_friend(user).await? {
        Some(chat) => nav::open_room(&chat),
        None => nav::push(Route::Secret),
    }
    Ok(())
}

pub(crate) fn secret_chats() -> NavPage {
    let page = Page { shown: signal(false), busy: signal(false), error: signal(None), owner: Owner::current() };
    let load = move || page.attempt(secret::refresh());
    load();
    let stands = move |as_this: Standing| secret::standing() == Some(as_this);
    ui::titled_page(tr!("Trò chuyện bí mật")).child(ui::grouped_body(
        view()
            .gap_3()
            .child(part(tr!("Chỉ hai bạn đọc được")).child(ui::hint(
                tr!("Tin nhắn, ảnh và file được mã hóa trên máy bạn và chỉ mở được trên máy người kia. Người quản lý máy chủ Wave cũng không đọc được. Máy chủ vẫn biết bạn nhắn với ai và vào lúc nào."),
            )))
            .child(ui::error_line(page.error))
            .child(when(|| secret::standing().is_none(), move || {
                when(move || page.busy.get(), || ui::hint(tr!("Đang tải…")).text_center())
                    .otherwise(move || view().items_center().child(ui::text_button(tr!("Thử lại"), load)))
            }))
            .child(when(move || stands(Standing::Off), move || off(page)))
            .child(when(move || stands(Standing::Here), move || here(page)))
            .child(when(move || stands(Standing::Elsewhere), move || elsewhere(page))),
    ))
}

fn part(title: &'static str) -> View {
    ui::card().px_4().pb_4().gap_3().child(ui::section(title))
}

fn off(page: Page) -> View {
    let start = move || {
        page.attempt(async move {
            secret::turn_on().await?;
            let _ = page.shown.try_set(true);
            Ok(())
        });
    };
    view()
        .gap_3()
        .child(ui::hint(tr!("Khi bật, bạn nhận một mã khôi phục. Giữ kỹ mã đó: mất cả máy lẫn mã thì không ai mở lại được tin cũ.")).px_4())
        .child(ui::primary_button(tr!("Bật trò chuyện bí mật"), move || !page.busy.get(), start))
}

fn here(page: Page) -> View {
    let Page { shown, .. } = page;
    let copied = signal(false);
    view()
        .gap_3()
        .child(
            part(tr!("Mã khôi phục của bạn"))
                .child(ui::hint(
                    tr!("Ghi lại và cất ở nơi an toàn, ngoài điện thoại này. Cần mã để đọc tin bí mật trên máy khác hoặc sau khi đăng xuất. Ai có mã này và vào được tài khoản của bạn thì đọc được các tin đó."),
                ))
                .child(when(shown, move || {
                    view()
                        .gap_3()
                        .child(
                            text(|| secret::code().map(|code| in_lines(&code)).unwrap_or_default())
                                .text_size(px(20.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_center()
                                .text_color(move || theme().card_foreground),
                        )
                        .child(
                            view()
                                .flex_row()
                                .justify_center()
                                .gap_2()
                                .child(ui::pill_button(tr!("Sao chép mã"), false, move || {
                                    drop(set_clipboard_text(secret::code().unwrap_or_default()));
                                    copied.set(true);
                                }))
                                .child(ui::pill_button(tr!("Tôi đã lưu mã"), true, move || {
                                    shown.set(false);
                                    copied.set(false);
                                })),
                        )
                        .child(when(copied, || ui::hint(tr!("Đã sao chép.")).text_center()))
                })
                .otherwise(move || {
                    view().items_center().child(ui::pill_button(tr!("Hiện mã khôi phục"), false, move || shown.set(true)))
                })),
        )
        .child(when(secret::any_shut, move || {
            part(tr!("Có trò chuyện cũ chưa mở được"))
                .child(ui::hint(tr!("Trò chuyện đó dùng mã khôi phục cũ của bạn. Còn giữ mã cũ thì nhập vào đây.")))
                .child(entry(page))
        }))
        .child(part(tr!("Bắt đầu thế nào")).child(ui::hint(
            tr!("Mở trang cá nhân của một người bạn, chạm Thêm rồi chọn Trò chuyện bí mật. Người đó cũng cần bật tính năng này. Trong đó không có tìm kiếm, sticker, cảm xúc, ghim, hẹn giờ gửi, bình chọn, chuyển tiếp và cuộc gọi."),
        )))
}

/// The two halves of a code, one under the other.
fn in_lines(code: &str) -> String {
    match code.char_indices().filter(|(_, c)| *c == '-').nth(3) {
        Some((middle, _)) => format!("{}\n{}", &code[..middle], &code[middle + 1..]),
        None => code.to_owned(),
    }
}

fn elsewhere(page: Page) -> View {
    let renew = move || {
        page.attempt(async move {
            let question = tr!("Tạo khóa mới? Tin bí mật cũ chỉ mở lại được khi bạn tìm thấy mã cũ. Bạn bè sẽ thấy khóa của bạn đã đổi.");
            if ui::confirm(question, tr!("Tạo khóa mới")).await {
                secret::turn_on().await?;
                let _ = page.shown.try_set(true);
            }
            Ok(())
        });
    };
    view()
        .gap_3()
        .child(
            part(tr!("Nhập mã khôi phục"))
                .child(ui::hint(tr!("Bạn đã bật trò chuyện bí mật trên máy khác. Nhập mã khôi phục để đọc và nhắn trên máy này.")))
                .child(entry(page)),
        )
        .child(
            part(tr!("Mất mã khôi phục?"))
                .child(ui::hint(tr!("Nếu còn máy cũ, mở mục này trên máy đó để xem mã. Nếu không, tạo khóa mới để trò chuyện bí mật từ bây giờ.")))
                .child(ui::danger_button(tr!("Tạo khóa mới"), move || !page.busy.get(), renew)),
        )
}

/// A field for a code, and what takes it.
fn entry(page: Page) -> View {
    let code = signal(String::new());
    let enter = move || {
        dismiss_keyboard();
        page.attempt(async move { secret::enter(&code.get_untracked()).await });
    };
    view()
        .gap_3()
        .child(ui::field(tr!("Mã 32 chữ và số"), code).auto_correct(false).max_length(60_u32))
        .child(ui::primary_button(tr!("Mở khóa"), move || !page.busy.get() && code.with(|code| !code.trim().is_empty()), enter))
}

/// What both compare, and whether the user did.
pub(crate) fn safety_code(conversation: String) -> NavPage {
    let page = ui::titled_page(tr!("Mã an toàn"));
    let Some(digits) = untracked(|| secret::safety_code(&conversation)) else {
        return page.child(ui::grouped_body(view().child(ui::hint(tr!("Chưa biết khóa của người này.")).text_center())));
    };
    let name = untracked(|| chat::conversation(&conversation)).map(|of| of.title).unwrap_or_default();
    let groups: Vec<&str> = digits.split(' ').collect();
    let lines = groups.chunks(4).map(|line| line.join("  ")).collect::<Vec<_>>().join("\n");
    let (asked, warned, set) = (conversation.clone(), conversation.clone(), conversation);
    let compared = computed(move || secret::compared(&asked));
    page.child(ui::grouped_body(
        view()
            .gap_3()
            .child(when(move || secret::has_new_key(&warned), {
                let name = name.clone();
                move || part(tr!("Khóa đã đổi")).child(ui::hint(tr!("{name} đang dùng khóa khác trước. Thường là vì họ đổi máy và mất mã khôi phục. Cũng có thể có người đứng giữa. Hãy so mã trước khi nhắn điều quan trọng.", name)))
            }))
            .child(
                part(tr!("So mã với người kia"))
                    .child(
                        text(lines)
                            .text_size(px(22.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_center()
                            .text_color(move || theme().card_foreground),
                    )
                    .child(ui::hint(tr!("Gặp nhau hoặc gọi điện, đọc mã này cho {name}. Hai máy hiện cùng một mã thì không ai đứng giữa. Đừng gửi mã qua Wave để so.", name))),
            )
            .child(ui::primary_button(
                move || if compared.get() { tr!("Bỏ đánh dấu đã so") } else { tr!("Hai mã giống nhau") },
                || true,
                move || secret::set_compared(&set, !compared.get_untracked()),
            )),
    ))
}

/// Under the messages of a chat this device cannot open.
pub(super) fn shut_bar() -> View {
    view()
        .items_center()
        .gap_2()
        .child(ui::hint(tr!("Máy này chưa có khóa của cuộc trò chuyện bí mật này.")).text_center())
        .child(ui::pill_button(tr!("Nhập mã khôi phục"), true, || nav::push(Route::Secret)))
}

/// Marks a chat as secret beside its name.
pub(super) fn mark(size: f32) -> View {
    view().label(tr!("Trò chuyện bí mật")).child(ui::icon(icons::LOCK_FILL, size).text_color(move || theme().primary))
}
