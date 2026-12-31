# Thành phần của người khác

[AGPL-3.0](LICENSE) áp dụng cho phần Wave tự viết. Những thứ dưới đây nằm trong repo nhưng giữ giấy phép riêng của chúng.

| Ở đâu | Là gì | Giấy phép |
|---|---|---|
| `src/icons/` (trừ `google.svg` và `wave.svg`) | [Phosphor Icons](https://phosphoricons.com) 2.1.1 | MIT, `src/icons/LICENSE` |
| `src/icons/google.svg` | Logo Google | Nhãn hiệu của Google, dùng theo quy định của nút đăng nhập Google |
| `assets/fonts/` | Be Vietnam Pro | SIL OFL 1.1, `assets/fonts/OFL.txt` |
| `src/fonts/` | Các kiểu chữ trên ảnh, từ [Google Fonts](https://github.com/google/fonts) | SIL OFL 1.1, `src/fonts/OFL.txt` |
| `assets/stickers/` | Fluent Emoji của Microsoft | MIT, `assets/stickers/LICENSE` |
| `supabase/stickers/` | Nhãn dán của nhiều tác giả | MIT, CC0 1.0 và CC BY 4.0, từng bộ ghi ở `supabase/stickers/CREDITS.md` |
| `android/libs/` | AndroidX, Firebase, DataTransport và các thư viện Java chúng cần | Apache 2.0, trừ những file ở mục dưới |
| `.agents/skills/`, `.claude/skills/` | [Supabase agent skills](https://github.com/supabase/agent-skills) | MIT |

`src/icons/wave.svg`, logo, và âm thanh trong `android/res/raw/` là của Wave.

## Thư viện Google không phải mã nguồn mở

Thông báo đẩy dùng Firebase Cloud Messaging, và nó cần vài thư viện mà Google chỉ phát hành ở dạng đã biên dịch, theo [Android Software Development Kit License](https://developer.android.com/studio/terms.html):

- `android/libs/play-services-*.aar`
- `android/libs/firebase-iid-interop-*.aar`
- `android/libs/firebase-measurement-connector-*.aar`

Chúng được tải nguyên bản từ kho Maven của Google bằng `node android/fetch-firebase.mjs`.

## Thư viện Rust

Không nằm trong repo; `Cargo.lock` ghi đúng phiên bản. Tất cả dùng giấy phép cho phép phân phối lại cùng AGPL-3.0 (MIT, Apache 2.0, BSD, ISC, Zlib, Unicode…). Xem danh sách: `cargo metadata --format-version 1`.
