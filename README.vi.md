<div align="center">

<img src="icon.svg" alt="" width="96">

# Wave

**App chat mã nguồn mở cho Android, viết bằng Rust.**

Nhắn tin, gọi thoại, gọi video và bảng tin cho bạn bè, chạy trên server của chính bạn.

[![Test](https://github.com/duysong435/ChatAppWave/actions/workflows/test.yml/badge.svg)](https://github.com/duysong435/ChatAppWave/actions/workflows/test.yml)
[![Giấy phép: AGPL-3.0](https://img.shields.io/badge/gi%E1%BA%A5y%20ph%C3%A9p-AGPL--3.0-006d63)](LICENSE)
![Android 8.0 trở lên](https://img.shields.io/badge/Android-8.0%2B-006d63)

[English](README.md) · **Tiếng Việt**

<img src=".github/images/chats.png" alt="Danh sách trò chuyện" width="24%">
<img src=".github/images/group.png" alt="Trò chuyện nhóm có bình chọn và sticker" width="24%">
<img src=".github/images/feed.png" alt="Bảng tin của bạn bè" width="24%">
<img src=".github/images/dark.png" alt="Trò chuyện hai người ở giao diện tối" width="24%">

</div>

## Wave là gì?

Wave là một app chat đầy đủ: phần app Android và phần server đều nằm trong repo này. Bạn có thể dựng một bản riêng cho gia đình, lớp học hay công ty, sửa theo ý mình, hoặc đọc code để xem một app chat hoạt động thế nào.

- **App** viết bằng Rust trên [Native Shell](https://nsh.dev), thêm một ít Java cho những việc Android bắt buộc, như thông báo và chuông cuộc gọi.
- **Server** là [Supabase](https://supabase.com): Postgres, Realtime, Storage và vài Edge Function. Không có máy chủ nào khác phải tự viết hay trông coi.

Giao diện có tiếng Việt và tiếng Anh. App theo ngôn ngữ của máy, và bạn có thể chọn ngôn ngữ khác trong app.

> [!IMPORTANT]
> Trò chuyện thường và nhóm **không** được mã hóa đầu cuối. Tin nhắn được mã hóa khi lưu trên server, nhưng server giải mã được để tìm kiếm và gửi thông báo, nên người điều hành server đọc được tin.
>
> **Trò chuyện bí mật** giữa hai người bạn thì được mã hóa đầu cuối: server không đọc được tin và file, nhưng vẫn biết ai nhắn với ai và lúc nào. Phần mã hóa này chưa được chuyên gia độc lập kiểm tra và không có forward secrecy. Nếu sự an toàn của bạn phụ thuộc vào nó, hãy dùng app đã được kiểm chứng, như Signal.

## Tính năng

| | |
|---|---|
| **Nhắn tin** | Trả lời, sửa, thu hồi, thả cảm xúc, ghim, chuyển tiếp, định dạng chữ, tìm kiếm, hẹn giờ gửi, tin tự xóa. Mất mạng thì tin chờ trên máy rồi tự gửi khi có mạng |
| **Ảnh, video, file** | Album, xem và chỉnh sửa ảnh, video tròn, tin thoại, ảnh xem một lần, file đến 25 MB |
| **Nhóm** | Đến 200 người, phó nhóm, quyền riêng từng người, bình chọn, nhắc tên, link mời kèm mã QR, chế độ chậm |
| **Gọi** | Thoại và video qua WebRTC; gọi nhóm đến 8 người (thoại) hoặc 4 người (video) |
| **Bạn bè** | Bảng tin, trang cá nhân, khoảnh khắc 24 giờ, ảnh nhanh kèm widget màn hình chính, tìm quanh đây |
| **Sticker** | Kho sticker miễn phí, tự tạo sticker và đăng bộ của mình |
| **Cá nhân hóa** | Giao diện sáng và tối, chủ đề và hình nền từng cuộc trò chuyện, biệt danh, nhãn, âm báo |
| **Riêng tư** | Trò chuyện bí mật mà server không đọc được, khóa ứng dụng, trò chuyện ẩn, xác minh hai bước, chặn, báo cáo, ẩn nội dung thông báo |
| **Hợp với Android** | Bong bóng chat, trả lời ngay trên thông báo, nhận nội dung chia sẻ từ app khác |

Giới hạn và cách hoạt động của từng tính năng: [sổ tay kỹ thuật](guide/README.md).

## Bắt đầu

Chưa có bản cài sẵn: bạn tự build từ mã nguồn.

### Thử code, không cần server

Chỉ cần [Rust](https://rustup.rs) bản stable. Test chạy app thật với một server giả, không cần mạng hay tài khoản nào (lần đầu cần mạng để tải thư viện).

```sh
git clone https://github.com/duysong435/ChatAppWave.git
cd ChatAppWave
cargo test --lib
```

### Chạy trên điện thoại

Cần thêm Node.js 22 trở lên, Android SDK và NDK, lệnh `nsh` **0.11.0** của [Native Shell](https://nsh.dev), [Supabase CLI](https://supabase.com/docs/guides/local-development/cli/getting-started), và một project Supabase (gói miễn phí là đủ để thử).

1. Tạo bảng và hàm trên project Supabase của bạn:

   ```sh
   supabase login
   supabase db push --remote=<project ref>
   ```

2. Trong dashboard của Supabase, tắt **Confirm email** (Authentication → Sign In / Providers → Email). Nếu để bật, bạn phải cài SMTP riêng, vì Supabase mặc định chỉ gửi email cho thành viên của project.
3. Chép `.env.example` thành `.env`, điền `SUPABASE_URL` và `SUPABASE_PUBLISHABLE_KEY`.
4. Cắm điện thoại hoặc mở máy ảo, rồi chạy:

   ```sh
   node build.mjs nsh run --target android
   ```

Vậy là đăng ký bằng email và nhắn tin được. Thông báo đẩy, đăng nhập bằng Google, SMS và sticker cần cài thêm: xem [Chạy server của riêng bạn](guide/README.md#chạy-server-của-riêng-bạn).

## Bên trong

```mermaid
flowchart LR
    pages["Màn hình<br/>src/pages"] --> state["Trạng thái, đồng bộ<br/>src/chat.rs, people.rs…"]
    state --> client["HTTP, WebSocket<br/>src/supabase"]
    client --> db[("Postgres<br/>RLS, RPC")]
    db -- Realtime --> client
    db --> push["Edge Function push"] --> fcm["Firebase"] --> phone["Thông báo"]
    phone1["Điện thoại A"] <-- "WebRTC: tiếng, hình" --> phone2["Điện thoại B"]
```

- **Database giữ mọi quyền.** Ai đọc được gì, làm được gì là do Row Level Security và các hàm SQL quyết định, không phải do app.
- **Gửi tin không phụ thuộc màn hình.** Tin vào hàng chờ trên máy và được gửi lần lượt, đúng thứ tự.
- **Hơn 400 test** bấm và gõ trên app thật như người dùng.

| Thư mục | Có gì |
|---|---|
| `src/` | App: màn hình, trạng thái, kết nối server, test |
| `android/` | Java, icon, âm thanh và thư viện cho Android |
| `supabase/` | Migration, Edge Function, sticker |
| `guide/` | Sổ tay kỹ thuật |
| `docs/` | Trang web: quyền riêng tư, xóa tài khoản |

## Đóng góp

Báo lỗi, đề xuất và pull request đều được chào đón, bằng tiếng Việt hoặc tiếng Anh.

- Bắt đầu từ [CONTRIBUTING.md](CONTRIBUTING.md).
- Gặp lỗi hoặc có ý tưởng: [mở một issue](https://github.com/duysong435/ChatAppWave/issues/new/choose).
- Tìm thấy lỗ hổng bảo mật: đừng mở issue, hãy làm theo [SECURITY.md](SECURITY.md).

## Giấy phép

Wave dùng giấy phép [AGPL-3.0](LICENSE). Bạn được dùng, sửa và phát hành lại. Nếu bạn phát hành bản đã sửa, hoặc cho người khác dùng nó qua mạng, thì phải công khai mã nguồn của bản đó theo cùng giấy phép.

Icon, font, sticker và một số thư viện là của người khác, theo giấy phép riêng của họ: [THIRD_PARTY.md](THIRD_PARTY.md). Cảm ơn [Native Shell](https://nsh.dev), [Supabase](https://supabase.com), [Phosphor Icons](https://phosphoricons.com), [Be Vietnam Pro](https://github.com/bettergui/BeVietnamPro) và các họa sĩ sticker.
