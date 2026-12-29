# ChatWave

App chat mobile viết bằng Rust trên [Native Shell](https://nsh.dev), server là Supabase.

## Cài đặt

1. Supabase dashboard → **SQL Editor** → chạy lần lượt các file trong `supabase/migrations/` theo thứ tự tên, mỗi file một lần. (Hoặc `supabase db push --remote=<project ref>`.)
2. Chép `.env.example` thành `.env`, điền Project URL và **publishable** (hoặc anon) key.
3. Chạy:

```sh
nsh run --target android   # emulator hoặc máy thật
nsh run                    # cửa sổ Windows, nhanh khi dev
cargo test                 # test headless, không cần server
```

## Mã hóa tin nhắn

Nội dung tin được mã hóa AES-256 khi lưu (cột `messages.sealed`); `messages.body` luôn rỗng. Khóa tên `message_key` nằm trong Supabase Vault. **Mất khóa là mất mọi tin**: khi chuyển sang project khác, chép khóa theo. Đây không phải mã hóa đầu cuối: máy chủ vẫn giải mã được để tìm kiếm và gửi thông báo. File và tên file không nằm trong phần này.

## Thông báo đẩy (Android)

Tin mới → trigger trong database → Edge Function `push` → Firebase Cloud Messaging → điện thoại. Khi app đang mở thì Realtime lo, không hiện thông báo.

Cài cho một project Supabase mới:

1. Edge Function secrets: `FIREBASE_SERVICE_ACCOUNT` (nội dung file khóa service account) và `PUSH_HOOK_SECRET` (chuỗi ngẫu nhiên dài).
2. `supabase functions deploy push --use-api --remote=<project ref>`
3. SQL Editor, với cùng chuỗi ngẫu nhiên đó:

```sql
select vault.create_secret('https://<project ref>.supabase.co/functions/v1/push', 'push_hook_url');
select vault.create_secret('<PUSH_HOOK_SECRET>', 'push_hook_secret');
```

Đổi project Firebase hoặc nâng phiên bản SDK: thay `google-services.json` / số phiên bản rồi chạy `node android/fetch-firebase.mjs`. File khóa service account là bí mật, không để trong thư mục này.

## Quên mật khẩu

Cần SMTP riêng: Supabase chỉ gửi email mặc định cho thành viên của project. Điền `SMTP_*` và `SUPABASE_ACCESS_TOKEN` trong `.env` rồi chạy `node supabase/setup-email.mjs`. Script cài SMTP và mẫu email có mã.

## Gọi thoại, gọi video

Các máy nối thẳng với nhau bằng WebRTC, chạy trong web view (`src/call/page.html`). Database đổ chuông và chuyển tín hiệu; tiếng và hình không đi qua Supabase.

- App hỏi địa chỉ mạng của mình qua STUN công khai của Google (`STUN_URL` trong `src/config.rs`).
- Nhiều mạng di động và mạng công ty chặn nối thẳng. Muốn gọi được ở đó cần máy chủ TURN: điền `TURN_*` trong `.env` rồi build lại.
- Gọi nhóm: mỗi máy gửi tiếng và hình đến từng máy khác, nên tối đa 8 người (thoại) hoặc 4 người (video). Đổi số này trong `private.group_call_limit`. Muốn đông hơn cần máy chủ chuyển tiếp (SFU, ví dụ LiveKit).
- Mỗi nhóm có một cuộc gọi tại một thời điểm. Chuông reo 1 phút; sau đó thành viên vẫn vào được từ dòng "Đang có cuộc gọi nhóm" trong phòng. Người cuối rời đi thì cuộc gọi kết thúc. Máy mất liên lạc 45 giây thì coi như đã rời.
- Ai được nhắn tin trong nhóm thì được bắt đầu cuộc gọi; mọi thành viên đều vào được. Nhóm đã tắt thông báo thì không đổ chuông.
- App đóng thì chỉ có thông báo, không đổ chuông toàn màn hình. Phòng đã tắt thông báo thì cuộc gọi cũng không báo khi app đóng.
- NSH 0.11.x chưa áp dụng `capabilities.webview.media` cho app Rust trên Android; `src/call/android.rs` làm thay. Bỏ đi khi NSH sửa.
- `nsh.json` có `capabilities`: quyền nào không liệt kê thì bị chặn. Đổi sang tên miền Supabase riêng thì thêm vào `network.hosts`.

## Cấu trúc

| Đường dẫn | Nội dung |
|---|---|
| `src/supabase/` | HTTP, auth, database, realtime (WebSocket) |
| `src/session.rs` | Phiên đăng nhập, refresh token |
| `src/chat.rs`, `src/chat/thread.rs` | Hội thoại, nhóm, outbox, đồng bộ sau khi mất mạng |
| `src/chat/cache.rs` | Bản lưu trên máy: danh sách, tin gần đây, tin chưa gửi |
| `src/push.rs`, `src/push/android.rs` | Đăng ký thiết bị, mở phòng từ thông báo |
| `supabase/functions/push/` | Gửi thông báo qua Firebase |
| `src/call.rs`, `src/call/` | Cuộc gọi: trạng thái, chuông, màn hình, trang WebRTC |
| `src/media.rs`, `src/media/` | File trên máy, tải lên, ghi âm, phát tin thoại |
| `src/people.rs` | Bạn bè, lời mời, chặn, ai đang online, ảnh đại diện |
| `src/pages/`, `src/ui.rs` | Các màn hình và control dùng chung |
| `supabase/migrations/` | Bảng, RLS, RPC |

## Quy tắc

- Chỉ bạn bè mới mở được chat mới hoặc thêm nhau vào nhóm. Chat đã có vẫn dùng được sau khi xóa bạn, trừ khi chặn.
- Nhóm tối đa 200 người. Trưởng nhóm đặt quyền cho thành viên: thêm bạn của mình (mặc định có), nhắn tin (có), sửa tên, ảnh, mô tả và ghim tin (không). Trưởng nhóm và phó nhóm luôn làm được cả ba; phó nhóm xóa được thành viên thường.
- Chỉ trưởng nhóm chọn phó nhóm, chuyển quyền trưởng nhóm, đổi quyền và giải tán nhóm. Giải tán xóa mọi tin nhắn với tất cả mọi người.
- Người mới vào nhóm chỉ đọc được tin từ lúc vào. Trưởng nhóm rời đi thì phó nhóm vào sớm nhất lên thay; không có phó nhóm thì thành viên vào sớm nhất.
- Thay đổi của nhóm hiện thành một dòng trong cuộc trò chuyện ("Lan đã thêm Minh"); dòng này không báo thông báo và không tính là tin chưa đọc.
- Mọi quy tắc trên do database giữ (RLS và RPC), không phải do app.
- File gửi tối đa 25 MB, chỉ người đọc được tin nhắn mới tải được. Ảnh đại diện tối đa 2 MB, công khai với ai có đường dẫn.
- Tin chưa gửi được lưu trên máy và tự gửi lại đúng thứ tự khi có mạng. Đăng xuất xóa hết dữ liệu trên máy.
- Xóa tài khoản cần vừa nhập mật khẩu (10 phút), và xóa luôn mọi tin nhắn người đó đã gửi.
