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

## Cấu trúc

| Đường dẫn | Nội dung |
|---|---|
| `src/supabase/` | HTTP, auth, database, realtime (WebSocket) |
| `src/session.rs` | Phiên đăng nhập, refresh token |
| `src/chat.rs`, `src/chat/thread.rs` | Hội thoại, nhóm, outbox, đồng bộ sau khi mất mạng |
| `src/chat/cache.rs` | Bản lưu trên máy: danh sách, tin gần đây, tin chưa gửi |
| `src/push.rs`, `src/push/android.rs` | Đăng ký thiết bị, mở phòng từ thông báo |
| `supabase/functions/push/` | Gửi thông báo qua Firebase |
| `src/people.rs` | Bạn bè, lời mời, chặn |
| `src/pages/`, `src/ui.rs` | Các màn hình và control dùng chung |
| `supabase/migrations/` | Bảng, RLS, RPC |

## Quy tắc

- Chỉ bạn bè mới mở được chat mới hoặc thêm nhau vào nhóm. Chat đã có vẫn dùng được sau khi xóa bạn, trừ khi chặn.
- Nhóm tối đa 200 người. Ai trong nhóm cũng thêm được bạn của mình; chỉ trưởng nhóm đổi tên và xóa người.
- Người mới vào nhóm chỉ đọc được tin từ lúc vào. Trưởng nhóm rời đi thì người vào sớm nhất lên thay.
- Mọi quy tắc trên do database giữ (RLS và RPC), không phải do app.
- Tin chưa gửi được lưu trên máy và tự gửi lại đúng thứ tự khi có mạng. Đăng xuất xóa hết dữ liệu trên máy.
- Xóa tài khoản cần vừa nhập mật khẩu (10 phút), và xóa luôn mọi tin nhắn người đó đã gửi.
