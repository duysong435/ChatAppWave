# Sổ tay kỹ thuật của Wave

Cách cài đặt server, và cách từng tính năng hoạt động: giới hạn, lý do, chỗ của nó trong code. Dành cho người dựng server riêng hoặc sửa code. Giới thiệu chung ở [README](../README.vi.md).

- **Cài đặt**: [Cài đặt](#cài-đặt) · [Chạy server của riêng bạn](#chạy-server-của-riêng-bạn) · [Thông báo đẩy](#thông-báo-đẩy-android) · [Quên mật khẩu](#quên-mật-khẩu) · [Google](#đăng-ký-bằng-google) · [Số điện thoại](#đăng-ký-bằng-số-điện-thoại) · [Trang web](#trang-web)
- **Tính năng**: [Mã hóa tin nhắn](#mã-hóa-tin-nhắn) · [Trò chuyện bí mật](#trò-chuyện-bí-mật) · [Tên người dùng](#tên-người-dùng) · [Đồng ý khi tạo tài khoản](#đồng-ý-khi-tạo-tài-khoản) · [Xác minh hai bước](#xác-minh-hai-bước) · [Gọi thoại, gọi video](#gọi-thoại-gọi-video) · [Giao diện](#giao-diện) · [Ngôn ngữ](#ngôn-ngữ) · [Nhắn tin](#nhắn-tin) · [Bảng tin và trang cá nhân](#bảng-tin-và-trang-cá-nhân) · [Quy tắc](#quy-tắc)
- **Vận hành và code**: [Xử lý báo cáo](#xử-lý-báo-cáo) · [Cấu trúc](#cấu-trúc)

Các lệnh dưới đây chạy từ thư mục gốc của repo.

## Cài đặt

Cần Rust bản stable, Node.js 22 trở lên, Android SDK và NDK, lệnh `nsh` 0.11.0. Chỉ chạy test thì cần mỗi Rust.

1. Supabase dashboard → **SQL Editor** → chạy lần lượt các file trong `supabase/migrations/` theo thứ tự tên, mỗi file một lần. (Hoặc `supabase db push --remote=<project ref>`.)
2. Dashboard → Authentication → Sign In / Providers → Email: tắt **Confirm email**. Để bật thì cần SMTP riêng (xem [Quên mật khẩu](#quên-mật-khẩu)), và người đăng ký phải xác nhận email rồi mới vào được.
3. Chép `.env.example` thành `.env`, điền Project URL và **publishable** (hoặc anon) key.
4. Chạy:

```sh
node build.mjs nsh run --target android   # emulator hoặc máy thật
node build.mjs cargo test                 # test headless, không cần server
```

`build.mjs` xóa các bản build cũ của app trong `target/` rồi chạy lệnh đứng sau. Gọi thẳng `nsh` hay `cargo` vẫn được, chỉ là không dọn. Bản cũ chỉ bị xóa khi bản mới cùng loại đã build xong, nên build lỗi vẫn còn bản trước để dùng. Thư viện đã biên dịch được giữ, nên build không chậm đi. Đang có build khác chạy thì không xóa gì.

### Chạy server của riêng bạn

Repo này trỏ tới server của Wave ở vài chỗ. Dựng server riêng thì đổi hết:

1. Tạo project Supabase, chạy các migration và điền `.env` như trên.
2. `docs/config.js`: địa chỉ, publishable key và email liên hệ của bạn, nếu dùng trang web trong `docs/`. Sửa `docs/privacy.html` cho đúng với cách bạn giữ dữ liệu.
3. `.mcp.json` và `.vscode/mcp.json`: `project_ref` của bạn, nếu dùng trợ lý AI với Supabase.
4. Thông báo đẩy: tạo project Firebase, thay `google-services.json`, rồi làm theo [Thông báo đẩy](#thông-báo-đẩy-android).
5. Link mời cần function `join`: `supabase functions deploy join --use-api --remote=<project ref>`. Nhãn dán cần `node supabase/setup-stickers.mjs`.
6. Google, SMS, email quên mật khẩu và TURN là tùy chọn, mỗi thứ có mục riêng bên dưới.

Phát hành app đã sửa, hoặc cho người khác dùng server đã sửa, thì phải cho họ mã nguồn của bản đó: AGPL-3.0 yêu cầu vậy.

## Mã hóa tin nhắn

Nội dung tin được mã hóa AES-256 khi lưu (cột `messages.sealed`); `messages.body` luôn rỗng. Khóa tên `message_key` nằm trong Supabase Vault. **Mất khóa là mất mọi tin**: khi chuyển sang project khác, chép khóa theo. Đây không phải mã hóa đầu cuối: máy chủ vẫn giải mã được để tìm kiếm và gửi thông báo. File và tên file không nằm trong phần này.

## Trò chuyện bí mật

Giữa hai người bạn, được mã hóa đầu cuối: người quản lý server không đọc được tin và file. Mở từ trang cá nhân của một người bạn → Thêm → Trò chuyện bí mật. Nó nằm riêng, có hình ổ khóa, bên cạnh trò chuyện thường với người đó. Cả hai phải bật trước ở Tài khoản → Trò chuyện bí mật.

- **Mã khôi phục**: 32 chữ và số (160 bit ngẫu nhiên), app tạo khi bật. Cặp khóa của người dùng được tính ra từ mã này, nên server không giữ bản sao nào của khóa bí mật. Máy mới, hoặc đăng nhập lại sau khi đăng xuất, cần nhập mã. Mất cả máy lẫn mã là mất các tin đó. Xem lại mã được trên máy đang có khóa.
- **Tạo khóa mới** khi mất mã: trò chuyện cũ giữ khóa cũ (nhập được mã cũ sau này), trò chuyện mới mở với khóa mới. Người kia thấy dòng "Khóa của người này đã đổi" cho đến khi họ xác nhận đã so mã.
- **Mã an toàn** (Chi tiết → Mã an toàn): 60 chữ số tính từ khóa công khai của hai người. Hai máy hiện giống nhau thì server không đưa khóa giả. App ghi nhớ hai khóa khi thấy trò chuyện lần đầu; sau đó server nói gì khác về khóa, hay nói trò chuyện này không bí mật, app cũng không theo.
- **Không có trong đó**, vì server phải đọc hoặc sẽ biết nội dung: tìm kiếm, hẹn giờ, nhắc hẹn, sticker, cảm xúc, ghim, dấu sao, bình chọn, ảnh xem một lần, chuyển tiếp, xem trước liên kết, danh sách file đã gửi. Cuộc gọi và bong bóng chat cũng không có. Có: trả lời, sửa, thu hồi, ảnh, video, file, tin thoại, video tròn, vị trí, danh thiếp, tự xóa, chủ đề, xuất ra file.
- **File** mở bằng cách lưu vào mục Tải xuống (app hỏi trước), vì app khác không đọc được file đã mã hóa.
- **Thông báo** chỉ nói có tin mới, không trả lời được từ thông báo. Báo cáo thì chỉ báo cáo người, không kèm tin.
- **App cũ** không thấy các trò chuyện này: `list_conversations` chỉ trả về khi gọi với `p_secret => true`.

Cách mã hóa (`src/secret/seal.rs`): khóa X25519 tính từ mã bằng HKDF-SHA256. Khóa của cuộc trò chuyện = HKDF của khóa chung X25519, với id cuộc trò chuyện và hai khóa công khai. Mỗi tin là JSON (chữ, tin được trả lời, mô tả và khóa của file), thêm khoảng trắng cho tròn 256 byte, mã hóa AES-256-GCM với nonce ngẫu nhiên, gắn với id cuộc trò chuyện, id tin và người gửi. Server lưu chuỗi `wave1:…` ở chỗ của nội dung tin. Mỗi file có khóa ngẫu nhiên riêng nằm trong tin; server chỉ thấy tên `secret` và dung lượng.

Phía server (`20270101000000_secret_chats.sql`): `private.secret_keys` giữ khóa công khai, `conversations.secret_keys` giữ hai khóa của cuộc trò chuyện. Trigger từ chối (CW045) mọi thứ không phải chuỗi đã mã hóa, dù gửi từ app nào.

**Giới hạn**: server vẫn biết ai nhắn với ai, lúc nào, dung lượng bao nhiêu, file nào gửi cùng nhau, và có thể giữ lại hoặc xóa tin. Không có forward secrecy: lộ mã khôi phục thì tin cũ đã bị lưu lại cũng đọc được. Khóa và tin đã mở nằm trong vùng riêng của app trên máy, không mã hóa thêm; sau khi đăng xuất, vết của chúng có thể còn trong file lưu trữ của app đến lần file đó được ghi lại. Ai phát hành app thì có thể phát hành bản đã sửa. Phần này chưa được chuyên gia độc lập kiểm tra.

## Thông báo đẩy (Android)

Tin mới (hay cuộc gọi, lời mời kết bạn, ảnh nhanh, cảm xúc thả vào ảnh nhanh) → database → Edge Function `push` → Firebase Cloud Messaging → điện thoại. Khi app đang mở thì Realtime lo, không hiện thông báo.

Lời mời kết bạn cũng có thông báo, kể cả khi app đang mở; bấm vào thì mở tab Bạn bè. Gửi, hủy rồi gửi lại nhiều lần thì người nhận chỉ được báo một lần trong 24 giờ. Tắt mọi thông báo thì lời mời cũng không báo; "Ẩn nội dung thông báo" giấu tên người mời. Trong cài đặt của Android, nó là một kênh riêng ("Lời mời kết bạn").

**Âm thanh**: tab Tài khoản → Âm thanh. Tin nhắn và cuộc gọi đến chọn riêng: 4 âm của Wave cho mỗi loại, âm của máy, im lặng (cuộc gọi vẫn rung), một nhạc chuông khác của máy, hoặc một file nhạc. Chọn riêng từng máy, đăng xuất vẫn giữ.

- **Riêng từng cuộc trò chuyện**: Chi tiết → Âm thanh, cũng chọn riêng tin nhắn và cuộc gọi; chỗ nào không chọn thì theo cài đặt chung. Chỉ có trên máy này, và mất khi đăng xuất hoặc rời cuộc trò chuyện.
- **File nhạc**: tối đa 20 MB (mp3, m4a, aac, ogg, opus, wav, flac). Cho tin nhắn thì dài tối đa 30 giây, vì mỗi tin phát hết cả file. App giữ một bản chép ở `sounds/` trong thư mục dữ liệu, nên xóa file gốc vẫn kêu; bản chép bị xóa khi không còn chỗ nào dùng.

- Android không cho đổi âm của một kênh thông báo đã tạo. Mỗi âm là một kênh (`messages_drop`, `ringing_dawn`…), dùng chung cho mọi cuộc trò chuyện có âm đó, và chỉ những kênh đang dùng tồn tại; kênh mới giữ mức ưu tiên của kênh chung (`Sounds.java`).
- Âm của thông báo do hệ thống phát (`com.android.systemui`), không phải app: file nhạc của người dùng phải được cấp quyền đọc cho hệ thống, và cấp lại mỗi lần báo vì quyền mất khi máy khởi động lại.
- Lời mời kết bạn luôn dùng âm "Sóng" của tin nhắn, vì tên kênh do máy chủ gửi. Máy đã có kênh này từ bản cũ thì giữ âm của máy.
- Âm của Wave do `node android/make-sounds.mjs` tạo vào `android/res/raw/`, không lấy từ đâu khác nên không vướng bản quyền. Thêm âm: thêm vào script và vào `src/sounds.rs`.
- Android 15 trở lên có thể tắt tiếng thông báo của một app trong 5 giây sau thông báo trước, kể cả cuộc gọi. Vì vậy cuộc gọi đến ngay sau một tin được báo lại một lần khi hết 5 giây (`Ringing.java`). Trong khoảng 1 phút sau tin nhắn, hệ thống có thể cho chuông kêu nhỏ hơn; người dùng tắt được ở Cài đặt → Thông báo của máy.
- App đang mở thì tin mới không kêu; cuộc gọi đến kêu bằng chuông đã chọn, theo âm lượng chuông và chế độ im lặng của máy.

**Bong bóng chat** (Android 11 trở lên): cuộc trò chuyện có tin mới nổi thành bong bóng trên các app khác; chạm để đọc và trả lời ngay ở đó.

- Người dùng chọn trong cài đặt của Android (Tài khoản → Bong bóng chat mở trang đó): mọi cuộc trò chuyện, chỉ những cuộc đã chọn, hoặc tắt. Mặc định của Android là "đã chọn": chọn bằng nút bong bóng ở góc thông báo.
- Bong bóng xuất hiện khi có tin mới, hoặc khi người dùng nhấn giữ một cuộc trò chuyện (nhóm hay hai người) trong danh sách và chọn **Mở bong bóng chat**: nó mở ra ngay, không kèm thông báo hay âm. Android chưa cho phép thì app nói rõ và dẫn tới cài đặt; máy không có bong bóng, bật "Ẩn nội dung thông báo", hoặc trò chuyện ẩn thì không có mục này. Mở cuộc trò chuyện đó trong app thì bong bóng đóng, vì app xóa thông báo của nó; tin sau lại hiện.
- Không gọi được trong bong bóng: nút "Mở trong Wave" dẫn sang app. Bật "Ẩn nội dung thông báo" thì không có bong bóng; trò chuyện ẩn cũng vậy, và ẩn một trò chuyện thì bong bóng đang có của nó biến mất. Có khóa ứng dụng thì bong bóng hỏi mã PIN riêng.
- Bong bóng là bản thứ hai của app chạy trong cùng tiến trình (`ChatHeadActivity.java`, `src/chat_head.rs`), chỉ có một cuộc trò chuyện. Hai bản chung `Storage`, không chung state: chúng theo dõi nhau qua `Storage::on_change` (phiên, khóa, bản nháp), và thay phiên nhau refresh token. Mỗi bản tự gửi tin của mình; bong bóng đóng khi chưa gửi xong thì app gửi nốt.
- Android chỉ cho bong bóng với thông báo gắn với một cuộc trò chuyện mà nó biết (shortcut), nên nhấn giữ icon Wave cũng thấy các cuộc trò chuyện gần đây. Đăng xuất hoặc bật "Ẩn nội dung thông báo" thì xóa hết.
- Lựa chọn bong bóng của một cuộc trò chuyện gắn với kênh thông báo: đổi âm tin nhắn thì Android quên những cuộc đã chọn.

Cài cho một project Supabase mới:

1. Edge Function secrets: `FIREBASE_SERVICE_ACCOUNT` (nội dung file khóa service account) và `PUSH_HOOK_SECRET` (chuỗi ngẫu nhiên dài).
2. `supabase functions deploy push --use-api --remote=<project ref>`
3. SQL Editor, với cùng chuỗi ngẫu nhiên đó:

```sql
select vault.create_secret('https://<project ref>.supabase.co/functions/v1/push', 'push_hook_url');
select vault.create_secret('<PUSH_HOOK_SECRET>', 'push_hook_secret');
```

Đổi project Firebase hoặc nâng phiên bản SDK: thay `google-services.json` / số phiên bản rồi chạy `node android/fetch-firebase.mjs`. Script gộp các jar thuần Java vào `android/libs/java-libraries.jar` (`android/merge-jars.mjs`): Windows giới hạn dòng lệnh 8191 ký tự, để rời từng file thì `nsh run --target android` báo "The command line is too long". File khóa service account là bí mật, không để trong thư mục này.

Xem trước liên kết cần thêm: `supabase functions deploy link-preview --use-api --remote=<project ref>`

## Quên mật khẩu

Cần SMTP riêng: Supabase chỉ gửi email mặc định cho thành viên của project. Điền `SMTP_*` và `SUPABASE_ACCESS_TOKEN` trong `.env` rồi chạy `node supabase/setup-email.mjs`. Script cài SMTP và mẫu email có mã.

## Tên người dùng

Người đăng ký bằng email hoặc số điện thoại chỉ nhập tên hiển thị. Server tạo tên người dùng từ đó (`private.username_for`): bỏ dấu và khoảng trắng, "Nguyễn Văn A" thành `nguyenvana`; trùng hoặc quá ngắn thì thêm số. Đổi sau ở tab Tài khoản → Sửa hồ sơ (RPC `set_username`): 3-20 ký tự gồm a-z, 0-9 và _, không trùng người khác. Đổi xong thì tên cũ trống, người khác lấy được, và mã QR, link cũ hết dùng được. App bản cũ gửi sẵn tên người dùng thì server vẫn nhận.

App bản mới cần migration `20261230230000_usernames.sql`: chạy nó trước khi phát hành app, nếu không thì không đăng ký được.

## Đồng ý khi tạo tài khoản

Ai tạo tài khoản cũng phải tự đánh dấu một ô: đồng ý với chính sách quyền riêng tư, và từ đủ 16 tuổi (hoặc từ đủ 13 tuổi và cha mẹ hay người giám hộ đăng ký cho). Ô để trống sẵn, vì theo Luật Bảo vệ dữ liệu cá nhân, im lặng không phải là đồng ý. Với Google, ô nằm ở trang chọn tên. Code ở `src/pages/consent.rs`.

- Bản chính sách đã đồng ý được lưu ở `agreed_policy` trong user metadata của tài khoản. Tài khoản tạo trước đó không có mục này và không bị hỏi lại. App chỉ hỏi, server không bắt buộc: app bản cũ vẫn đăng ký được.
- Sửa chính sách thì đổi ngày trong `docs/privacy.html` và `VERSION` trong `consent.rs`; một test báo khi hai ngày lệch nhau.
- Liên kết đến chính sách có ở trang đăng nhập và tab Tài khoản. Địa chỉ ở `POLICY` trong `consent.rs`: đổi nếu trang web của bạn ở chỗ khác.

## Đăng ký bằng Google

Nút "Tiếp tục với Google" ở trang đăng nhập mở trang của Google trong trình duyệt rồi quay về app bằng `chatwave://auth` (`src/google.rs`, OAuth với PKCE). Người mới chọn tên người dùng (có gợi ý từ tên Google) rồi vào app; người đã có tài khoản Google ở Wave vào thẳng. Nút chỉ hiện khi server đã bật Google.

Bật lần đầu:

1. [Google Cloud Console](https://console.cloud.google.com/auth/clients): điền Branding và Audience (External; thêm `supabase.co` vào Authorized domains), rồi tạo OAuth client loại **Web application** với Authorized redirect URI là `https://<project ref>.supabase.co/auth/v1/callback`. Phạm vi mặc định (tên, email) là đủ. Client secret chỉ hiện một lần lúc tạo. App chỉ xin tên và email thì ai cũng đăng nhập được ngay cả khi còn ở chế độ Testing; phát hành thật thì bấm **Publish app**, cần link trang chủ và chính sách quyền riêng tư. Tải logo lên là Google bắt xác minh thương hiệu.
2. Điền `GOOGLE_CLIENT_ID` và `GOOGLE_CLIENT_SECRET` trong `.env`. Hai giá trị này không được biên dịch vào app.
3. Chạy migration `20261230190000_google.sql`, rồi `node supabase/setup-google.mjs --check` và `node supabase/setup-google.mjs`. Tắt: thêm `--off`.

- Trang của Google ghi tên miền `….supabase.co`. Muốn hiện tên miền riêng thì cần Custom Domain của Supabase (trả phí).
- Email Google trùng với một tài khoản có sẵn thì vào chính tài khoản đó. Server không bắt xác nhận email khi đăng ký bằng mật khẩu, nên người đăng ký trước có thể không phải chủ email. Vì vậy lần đầu vào bằng Google, app hỏi mật khẩu của tài khoản đó (`src/pages/join_google.rs`): đúng thì giữ nguyên hết, không thiết bị nào bị đăng xuất; "Tôi không biết mật khẩu" thì mật khẩu, số điện thoại đăng nhập và mọi phiên khác bị xóa. Chưa trả lời thì chưa vào được, và lần sau hỏi lại. Chỉ phiên đến từ Google mới trả lời được, sai tối đa 10 lần. Cần migration `20261231000000_google_asks_first.sql`.
- Tài khoản tạo bằng Google chưa có mật khẩu. Trang Tài khoản cho xác nhận bằng Google để tạo mật khẩu hoặc xóa tài khoản; tạo mật khẩu rồi thì đăng nhập được bằng cả hai cách.

## Xác minh hai bước

Tab Tài khoản → Xác minh hai bước (`src/pages/two_step.rs`, `src/supabase/factors.rs`). Ai bật thì sau mật khẩu, Google, hoặc mã đặt lại mật khẩu còn phải nhập mã 6 số của một ứng dụng xác thực (TOTP của Supabase Auth). Mặc định tắt.

- **Bật**: nhập mật khẩu (hoặc xác nhận bằng Google), thêm khóa vào ứng dụng xác thực, nhập mã đầu tiên. Bật xong thì các thiết bị khác bị đăng xuất (Supabase tự làm việc này).
- **Mã khôi phục**: 20 số, hiện một lần ngay sau khi bật. Mất ứng dụng xác thực thì nhập nó vào ô mã: nó tắt xác minh hai bước và chỉ dùng được một lần. Sai 5 lần liên tiếp thì mỗi lần sau phải chờ 10 phút. Tắt rồi thì bản băm của mã cũ còn trên server, không có tác dụng gì, đến khi bật lại (mã mới thay nó) hoặc xóa tài khoản. Mất cả hai thì không tự vào lại được; người quản trị xóa dòng của người đó trong `auth.mfa_factors` sau khi chắc chắn đó là chủ tài khoản.
- Đổi mật khẩu, xóa tài khoản, đặt lại PIN trò chuyện ẩn, tạo mã khôi phục mới và tắt đều hỏi lại mật khẩu cùng mã (`src/pages/proof.rs`).
- **Server giữ quy tắc này**, không phải app: PostgREST gọi `public.check_session` trước mỗi yêu cầu và từ chối phiên còn nợ mã (`CW038`), trừ `use_recovery_code`. File và Realtime không đi qua đó nên có policy `restrictive` riêng (`private.gave_code`). Bảng mới thêm vào publication `supabase_realtime` cũng cần policy này. App bản cũ không có bước nhập mã, nên người đã bật phải dùng bản mới.
- Cần migration `20261231200000_two_step.sql` rồi `20261231210000_two_step_required.sql`. Nếu mọi yêu cầu đều lỗi vì hàm kiểm tra, gỡ nó bằng hai lệnh ghi ở đầu file thứ hai.
- Người vào bằng Google lần đầu, trùng email với một tài khoản đã bật xác minh hai bước, cũng phải có mã của tài khoản đó.

## Đăng ký bằng số điện thoại

Ô đăng nhập nhận email hoặc số điện thoại; số viết không có mã nước là số Việt Nam (`src/phone.rs`). Đăng ký bằng số: nhập mã trong SMS rồi vào app, từ đó đăng nhập bằng số và mật khẩu, không tốn SMS nữa. Quên mật khẩu cũng dùng mã SMS.

- SMS gửi qua eSMS.vn bằng Edge Function `send-sms` (hook "Send SMS" của Supabase Auth). Chưa bật thì app báo "Máy chủ chưa bật đăng ký bằng số điện thoại."; đăng ký bằng email vẫn chạy.
- Bật: điền `ESMS_*` trong `.env`, chạy `node supabase/setup-sms.mjs --check` (không gửi tin, không tốn tiền), rồi `supabase functions deploy send-sms --use-api --remote=<project ref>` và `node supabase/setup-sms.mjs`. Tắt: `node supabase/setup-sms.mjs --off`.
- `ESMS_SANDBOX=1` là chạy thử, không gửi tin. Đổi gì trong `ESMS_*` thì chạy lại script. Không bật danh sách IP được phép ở eSMS: Supabase không có IP cố định.
- Có `ESMS_BRANDNAME` thì gửi bằng tên đó (nội dung phải đúng mẫu đã đăng ký với nhà mạng); để trống thì gửi bằng đầu số cố định của eSMS.
- Mã sống 10 phút, 60 giây mới gửi lại được. Chỉ gửi đến số di động Việt Nam, tối đa 30 tin mỗi giờ cho cả app (`rate_limit_sms_sent`), để không ai gửi SMS hàng loạt bằng tiền của bạn. Đông người dùng thì tăng số này.
- Hồ sơ chỉ được tạo khi số hoặc email đã xác nhận. Người nhập đúng mã đặt lại mật khẩu và tên, vì người khác có thể đã thử số đó trước.
- Số đăng ký không hiện cho ai. Muốn bạn bè tìm bằng số thì nhập số riêng ở tab Bạn bè.

## Gọi thoại, gọi video

Các máy nối thẳng với nhau bằng WebRTC, chạy trong web view (`src/call/page.html`). Database đổ chuông và chuyển tín hiệu; tiếng và hình không đi qua Supabase.

- App hỏi địa chỉ mạng của mình qua STUN công khai của Google (`STUN_URL` trong `src/config.rs`).
- Nhiều mạng di động và mạng công ty chặn nối thẳng. Ở đó cuộc gọi đi qua máy chủ TURN của Cloudflare (Realtime); nội dung vẫn được mã hóa giữa các máy. Edge Function `turn` cấp mật khẩu dùng trong 6 giờ, chỉ cho người đang có cuộc gọi; app hỏi nó trong lúc đổ chuông, chờ tối đa 5 giây, không được thì chỉ nối thẳng. Function chạy cạnh database (`forceFunctionRegion` trong `db.rs`): đổi vùng của project thì đổi cả ở đó.
- Cài TURN: trong Cloudflare vào Realtime → TURN Server, tạo một TURN key (không phải SFU App: cũng có id và token nhưng không dùng được), điền `TURN_KEY_ID` và `TURN_KEY_API_TOKEN` vào `.env`, rồi đưa hai dòng đó lên Edge Function secrets và chạy `supabase functions deploy turn --use-api --remote=<project ref>`. Cloudflare miễn phí 1.000 GB mỗi tháng. Máy chủ TURN khác có mật khẩu cố định thì điền `TURN_URL`, `TURN_USERNAME`, `TURN_PASSWORD` rồi build lại: app dùng nó và không hỏi function.
- Gọi nhóm: mỗi máy gửi tiếng và hình đến từng máy khác, nên tối đa 8 người (thoại) hoặc 4 người (video). Đổi số này trong `private.group_call_limit`. Muốn đông hơn cần máy chủ chuyển tiếp (SFU, ví dụ LiveKit).
- Mỗi nhóm có một cuộc gọi tại một thời điểm. Chuông reo 1 phút; sau đó thành viên vẫn vào được từ dòng "Đang có cuộc gọi nhóm" trong phòng. Người cuối rời đi thì cuộc gọi kết thúc. Máy mất liên lạc 45 giây thì coi như đã rời.
- Ai được nhắn tin trong nhóm thì được bắt đầu cuộc gọi; mọi thành viên đều vào được. Nhóm đã tắt thông báo thì không đổ chuông.
- Loa ngoài: gọi thoại bắt đầu ở loa trong, gọi video và gọi nhóm bắt đầu ở loa ngoài; đang cắm hay nối tai nghe thì nghe ở tai nghe trước. Nút "Loa ngoài" đổi qua lại. Nghe ở loa trong thì màn hình tắt khi áp máy vào tai. Phần này ở `CallAudio.java`, chỉ có trên Android.
- Người gọi nghe một trong hai tiếng: chuông hai nốt khi máy bên kia đã nhận được cuộc gọi (màn hình ghi "Đang đổ chuông…"), hoặc một tiếng "tút" trầm mỗi 3 giây khi chưa máy nào nhận được (ghi "Đang gọi…"). Máy bên kia nhận được nghĩa là máy đó đang đổ chuông, kể cả khi app đóng. Trong nhóm, chỉ cần một người nhận được. Tiếng do `src/call/ring.rs` tạo.
- Hình không chờ tiếng: WebRTC mặc định giữ hình lại để khớp với tiếng, nên máy nào gửi tiếng muộn thì hình cũng muộn theo. App tách hai thứ ra (`apart` trong `page.html`). Tiếng đến muộn thì miệng và tiếng lệch nhau, nhưng hình vẫn đúng lúc.
- Nối nhanh: bấm "Nghe" là mở camera ngay, trong lúc server còn trả lời; máy kia chỉ nhận tín hiệu sau khi server xác nhận. Các địa chỉ mạng tìm được trong 0,3 giây đầu đi chung với lời mời nối (`describe` trong `page.html`), vì mỗi tín hiệu là một yêu cầu lên server, gửi lần lượt.
- Chất lượng hình (`size` và `thrift`): gọi hai người xin camera 1280 × 720, tối đa 1,7 Mbit/giây, bắt đầu ở cỡ nhỏ hơn 1,5 lần rồi cứ 2 giây xem máy có theo kịp không để nét lên hoặc nhỏ đi (`pace`); gọi nhóm khi có hai người 640 × 480, 700 kbit/giây; từ ba người 320 × 240, 250 kbit/giây cho mỗi người. Mạng hay máy yếu thì WebRTC tự giảm. Tiếng được ưu tiên hơn hình.
- Cuộc gọi đi qua máy chủ TURN thì gửi hình ít hơn, vì TURN tính tiền theo GB: 800 kbit/giây khi gọi hai người, 400 trong nhóm có hai người, 200 cho mỗi người từ ba người. Chỉ cần một trong hai máy đi qua TURN là cả hai cùng giảm; đổi sang nối thẳng thì nét lại trong 2 giây (`around`, `look`).
- Mất mạng hay đổi Wi-Fi sang 4G: sau 4 giây hai máy tự tìm đường mới, và thử lại đến khi nối được (`seek`).
- Ô hình của mình kéo đi được; thả tay thì nó vào góc gần nhất.
- Tắt camera thì camera đóng hẳn sau 1 giây (đèn báo tắt, đỡ tốn pin), và ô hình của mình biến mất trên cả hai máy; máy kia hiện "Camera đang tắt" (trong nhóm: chữ cái đầu của tên).
- App đóng, ở nền hoặc máy đang khóa: máy đổ chuông và hiện màn hình cuộc gọi đến (`android/java/`). "Nghe" mở app rồi vào cuộc gọi, máy đang khóa thì phải mở khóa trước; "Từ chối" không cần mở app. Phòng đã tắt thông báo thì không đổ chuông.
- Android 14 trở lên có thể chưa cho app hiện toàn màn hình; khi đó cuộc gọi hiện ở dạng thông báo có chuông. Bật trong Cài đặt → Ứng dụng → Wave → Thông báo toàn màn hình. Máy Xiaomi, Oppo, Vivo có thể chặn app chạy nền; cần cho phép tự khởi chạy.
- Sửa Java trong `android/java/` thì chạy lại `node android/build-java.mjs` để tạo `android/chatwave.jar`.
- NSH 0.11.x chưa áp dụng `capabilities.webview.media` cho app Rust trên Android; `src/call/android.rs` làm thay. Bỏ đi khi NSH sửa.
- `nsh.json` có `capabilities`: quyền nào không liệt kê thì bị chặn. Đổi sang tên miền Supabase riêng thì thêm vào `network.hosts`.
- Logo: `icon.svg` là icon trên Windows, `android/icon/` là các lớp icon của Android (`monochrome` để đổi theo màu máy; NSH chỉ nhận PNG, mỗi file là SVG cùng tên vẽ ra ở 432×432). Hình sóng còn được chép ở `src/icons/wave.svg` (trang đăng nhập) và `android/res/drawable/ic_notification.xml` (thông báo): sửa thì sửa cả bốn chỗ.

## Giao diện

- Màu ở `theme.json` (sáng và tối). Test `the_app_can_be_read` trong `src/look.rs` đòi mỗi cặp chữ và nền tương phản từ 4.5:1 trở lên: thêm cặp màu mới thì thêm vào đó.
- Font Be Vietnam Pro nằm trong `assets/fonts/` (giấy phép SIL OFL ở `OFL.txt`, phải đi kèm font). File trong `assets/` được đưa vào app khi build. Chỉ có các độ đậm 400, 500, 600, 700, 800. 18 phông để viết chữ lên ảnh nằm riêng ở `src/fonts/` (xem Chỉnh sửa ảnh): để trong `assets/` thì lần nào mở app cũng phải nạp.
- Bốn tab có tiêu đề lớn và thanh tab tự vẽ (`src/pages/home.rs`). Hiện chỉ làm giao diện cho Android; giao diện Windows sau này sẽ thiết kế riêng. Chỉ tab đang mở có chữ; tên các tab khác dành cho trình đọc màn hình. Các trang khác vẫn dùng header của hệ thống: tạo trang bằng `ui::titled_page` để tên trang dùng đúng font của app.
- Khi chưa có ảnh đại diện: người là ô vuông bo tròn, nhóm là hình chín cánh (`ui::disc`). Ảnh thật cũng được cắt theo hình đó.

## Ngôn ngữ

- App có tiếng Việt và tiếng Anh. Chọn ở tab Tài khoản, mục Ngôn ngữ; chưa đăng nhập thì có nút ở cuối trang đăng nhập. Mặc định theo ngôn ngữ của máy: máy tiếng Việt thì app tiếng Việt, máy tiếng Anh hoặc bất kỳ ngôn ngữ nào khác thì app tiếng Anh. Chỉ xét ngôn ngữ đứng đầu trong cài đặt máy; máy tiếng Pháp có thêm tiếng Việt ở hàng hai vẫn là tiếng Anh. Android tự đưa ngôn ngữ app có lên đầu danh sách của app, nên phải đọc qua `Language.phone()`, không dùng `locale_settings()`. Đổi ngôn ngữ máy thì app đổi theo. Lựa chọn lưu trên máy và còn nguyên khi đăng xuất.
- Trong code, câu chữ viết bằng tiếng Việt và bọc trong `tr!("…")`; câu tiếng Anh nằm ở `src/language/english.rs`, tra theo câu tiếng Việt. Câu có giá trị: `tr!("Còn {left} ngày", left)`, hoặc `{0}` cho biểu thức. Số ít và số nhiều trong tiếng Anh cách nhau bằng `|`, chọn theo giá trị đầu tiên. Một từ có hai nghĩa trong tiếng Anh thì dùng `language::either("…", "…")`. Test `every_text_has_an_english_one` báo câu nào chưa có bản dịch.
- Đổi ngôn ngữ thì các trang được tạo lại, trang đang mở vẫn mở. Màn hình cuộc gọi giữ ngôn ngữ cũ đến hết cuộc gọi, vì trang đó đang giữ kết nối.
- Database ghi sự kiện nhóm, cuộc gọi và "📷 Ảnh"… bằng tiếng Việt. App dịch lúc hiển thị (`src/language/server.rs`), nên tin cũ cũng đổi theo và mỗi người đọc bằng ngôn ngữ của mình. Thêm một câu như vậy ở SQL thì thêm cả ở đó.
- Nhắc cả nhóm ghi vào tin là "@Tất cả" hoặc "@Everyone" tùy ngôn ngữ người gửi; app hiểu cả hai. App bản cũ vẫn báo đúng người, chỉ không tô màu chữ "@Everyone".
- Thông báo: máy gửi ngôn ngữ của mình lên khi đăng ký (`push_devices.language`), các hàm `…push_targets` viết câu theo ngôn ngữ đó. App bản cũ nhận tiếng Việt. Câu do Java tự viết (nút Trả lời, tên kênh, widget) dùng `Language.say` trong `android/java/`. Tên widget trong danh sách của máy theo ngôn ngữ của máy (`android/res/values*/wave.xml`).
- Chưa dịch: trang web ở `docs/`, trang mở link mời, và tên các bộ sticker trên máy chủ.

## Nhắn tin

- **Sửa tin**: tin chữ của mình, trong 48 giờ sau khi gửi; hiện "Đã sửa". Tin chuyển tiếp, file và bình chọn không sửa được.
- **Kiểu chữ**: chọn chữ trong ô nhập, thanh nút hiện ra: đậm, nghiêng, gạch ngang, chữ đều, che. App ghi dấu quanh chữ (`*đậm*`, `_nghiêng_`, `~gạch~`, `` `đều` ``, `||che||`), nên gõ tay cũng được và app bản cũ thấy các dấu đó. Chữ bị che hiện ra khi chạm; danh sách, trích dẫn và thông báo vẫn che (`private.line` ở máy chủ, `words::unmarked` ở app).
- **Khay ảnh** (nút + trong ô chat): ảnh và video trên máy hiện ngay dưới ô nhập, chỗ bảng sticker. Vuốt lên để mở rộng, vuốt xuống để thu nhỏ rồi đóng. Hàng trên cùng gửi thứ khác: file, video tròn, vị trí, danh thiếp, bình chọn, hẹn giờ.
  - Chạm để chọn, có đánh số thứ tự, tối đa 10. Ảnh đi trước thành một album, video sau. Bấm vào ô nhập để viết thêm: khay đóng, ảnh đã chọn vẫn chờ trên ô nhập và gửi cùng chữ. Nhóm đang ở chế độ chậm thì chữ ở lại trong ô nhập, trừ với trưởng nhóm và phó nhóm.
  - Cần quyền xem ảnh; chưa có thì app hỏi lại mỗi lần mở khay (xem Xin quyền). Android 14 trở lên cho chọn "một số ảnh": khay chỉ hiện các ảnh đó, "Chọn thêm" để đổi. Không cho phép thì vẫn chọn được bằng trình chọn ảnh của máy.
  - Ảnh gửi được thu về 1600 px và bỏ thông tin máy ảnh ghi kèm, như nơi chụp (ảnh GIF gửi nguyên). Hình nhỏ của khay nằm ở `gallery/` trong thư mục của app, xóa khi mở app lại và khi đăng xuất. Code: `src/gallery.rs`, `src/pages/room/tray.rs`, `Gallery.java`.
  - Google Play yêu cầu khai báo lý do dùng `READ_MEDIA_IMAGES` và `READ_MEDIA_VIDEO` khi đăng app.
- **Ảnh gửi cùng lúc** thành một album: mỗi ảnh vẫn là một tin riêng (thả cảm xúc, trả lời, thu hồi từng ảnh), các tin mang cùng `messages.album`. App bản cũ hiện từng ảnh một.
- **Xem ảnh** (`src/pages/picture.rs`): chạm một ảnh trong cuộc trò chuyện, trang file hoặc bài đăng. Trên cùng là người gửi, gửi cách đây bao lâu, nút lưu về máy và nút ba chấm (đánh dấu sao, lưu vào Tin nhắn đã lưu, thu hồi hoặc báo cáo). Dưới cùng là ba cảm xúc, chỉnh sửa và chuyển tiếp. Chụm hai ngón hoặc chạm hai lần để phóng to, chạm một lần để ẩn hay hiện các thanh. Dấu "HD" chỉ cho biết cạnh ngắn của ảnh từ 720 px trở lên: app luôn hiện ảnh đúng như lúc gửi, không có bản nét hơn để tải.
  - Cảm xúc, chuyển tiếp và nút ba chấm cần tin nhắn đang có trên máy, nên ảnh của bài đăng, và ảnh cũ mở từ trang file, không có.
  - Lưu về máy: vào thư mục `Pictures/Wave`, cần Android 10 trở lên (`Export.java`).
- **Chỉnh sửa ảnh** (`src/pages/edit_picture.rs`, các phép sửa ở `src/media/edit.rs`): cắt, xoay, lật, vẽ (12 màu, 3 cỡ nét), viết chữ, hoàn tác từng bước. Ảnh gốc không đổi. Ảnh động (GIF) không sửa được. Ảnh sửa được thu về tối đa 2048 px. Chữ do Android vẽ nên khi test trên máy tính không vẽ được.
  - Mở từ ba nơi: một ảnh đang xem (gửi thành tin mới vào cuộc trò chuyện đó, hoặc lưu về máy; ảnh bài đăng chỉ lưu được), khay ảnh khi chọn đúng một ảnh (nút bút chì; sửa xong bấm "Gửi"), và Ảnh nhanh trước khi gửi (nút "Chỉnh sửa"; "Xong" thì về trang chụp).
  - Chữ: 19 phông, 4 kiểu (bóng, viền, nền, trơn). Kéo để đặt chỗ, chụm hai ngón để đổi cỡ và xoay.
  - Phông ở `src/fonts/`, danh sách ở `src/fonts.rs`, đều có đủ chữ tiếng Việt và theo giấy phép SIL OFL (`src/fonts/OFL.txt`, phải đi kèm phông). Không sửa hay cắt bớt file phông: vài phông giữ tên riêng. App chỉ nạp phông khi người dùng mở phần viết chữ. Thêm phông thì phải kiểm tra đủ dấu tiếng Việt.
- **Video**: chọn được đến 100 MB. Trước khi gửi, điện thoại nén về H.264 tối đa 720p, 30 hình/giây (`android/java/com/chatwave/app/Shrink.java`, chỉ dùng codec của máy); tiếng giữ nguyên. Nén xong phải dưới 25 MB, khoảng 5 phút trở lại; dài hơn thì báo không gửi được. Video từ 2 MB và trên 3,5 Mbit/giây mới nén. Nén không được (tiếng không phải AAC, HDR trên Android 11 trở xuống…) thì gửi file gốc nếu dưới 25 MB. Trên Windows không nén. Máy chủ lưu như file, thêm kích thước và thời lượng do điện thoại người gửi đọc (`src/media/video_android.rs`); video không đọc được thì gửi như file thường. Video đến 5 MB tự tải khi hiện ra, lớn hơn thì bấm mới tải; phải tải xong mới xem được.
- **Video tròn** (nút + → Video tròn, chỉ Android): quay tối đa 1 phút trong khung tròn, đổi được camera trước, sau cả khi đang quay. Bấm gửi là gửi luôn. Rời app khi đang quay thì dừng quay, phần đã quay vẫn gửi được; có cuộc gọi đến thì bỏ. Trong cuộc trò chuyện, chạm để phát ngay tại chỗ, chạm lần nữa để tạm dừng; mỗi lúc chỉ một video tròn hoặc một tin thoại phát. Camera là một trang web trong app (`src/pages/room/round/page.html`), như cuộc gọi: 384 × 384, khoảng 1 Mbit/giây, WebM (VP8, Opus). Trang đó ghi file không có độ dài, và Android 13 chỉ phát nửa giây đầu của file như vậy, nên app điền độ dài trước khi gửi, và cho cả video của bản cũ khi tải về (`src/media/webm.rs`). Máy chủ lưu như video thường, nhận ra nhờ tên file bắt đầu bằng `wave-round.`, nên app bản cũ hiện một video vuông. Migration: `20261231220000_round_videos.sql` (chữ "Video tròn" trong danh sách và thông báo).
- **Nhận chia sẻ**: chữ, liên kết và file từ nút Chia sẻ của app khác (Android). Khai báo ở `fileTypes` trong `nsh.json`, code ở `src/share.rs`.
- **Chuyển tiếp**: file được chép ngay trên máy chủ, không tải về điện thoại.
- **Tin nhắn đã lưu**: cuộc trò chuyện chỉ có mình, mở từ tab Tài khoản hoặc "Lưu lại" khi nhấn giữ một tin.
- **Xin quyền** (`src/permit.rs`: ảnh, camera, micro, danh bạ, vị trí, thông báo): dùng tính năng nào thì hỏi quyền đó, chưa cho thì lần sau hỏi lại. Android chỉ hiện câu hỏi của máy hai lần; sau đó Wave tự hiện hộp thoại chỉ từng bước cách bật và mở trang cài đặt của app. App không thể tự cấp quyền thay người dùng.
- **Bình chọn** (trong nhóm): 2 đến 10 lựa chọn, chọn một hoặc nhiều. Ai cũng đổi hoặc bỏ phiếu được cho đến khi người tạo kết thúc, hoặc đến hạn đặt lúc tạo (xa nhất một năm). Nhấn giữ → Ai đã chọn để xem từng người. "Ẩn người chọn": thành viên chỉ thấy số phiếu; máy chủ vẫn lưu ai chọn gì (`private.hidden_votes`) để mỗi người đổi được phiếu của mình. "Đố vui": một đáp án đúng, trả lời một lần; số phiếu và đáp án chỉ hiện sau khi trả lời hoặc khi kết thúc. Máy chủ giữ các quy tắc này, nên app bản cũ hiện chúng như bình chọn thường nhưng không lách được. Câu hỏi và lựa chọn được mã hóa như tin thường.
- **Chủ đề**: 7 bộ màu cho từng cuộc trò chuyện (Chi tiết → Chủ đề), mọi người trong đó cùng thấy. Trong nhóm, ai sửa được thông tin nhóm thì đổi được. Màu ở `src/look.rs`; thêm bộ màu mới thì thêm cả vào `private.set_theme` và ràng buộc của cột `conversations.theme`.
- **Hình nền**: ảnh từ máy hoặc 7 mẫu, cho một hay mọi cuộc trò chuyện (Chi tiết → Hình nền). Chỉ lưu trên máy, chỉ người dùng thấy; đăng xuất thì xóa. Kéo thanh "Độ mờ hình nền" để làm mờ từ 0 đến 100%, ở trang Hình nền hoặc Chủ đề; độ mờ cũng chỉ lưu trên máy. Mẫu có sẵn chỉ mờ được từ Android 12 trở lên, ảnh thì máy nào cũng được. Như chủ đề, chọn chỉ để xem thử, bấm "Áp dụng" mới đổi. Code ở `src/wallpaper.rs`.
- **Tin nhắn tự xóa**: 1 giờ, 1 ngày, 7 ngày hoặc 30 ngày, tính từ lúc gửi; chỉ áp dụng cho tin gửi sau khi bật. `pg_cron` xóa mỗi phút; máy người dùng tự xóa bản của mình đúng giờ, kể cả khi không có mạng. File đi kèm do app của người gửi xóa sau đó một ngày trở lên, ở lần mở app kế tiếp; trong lúc chờ không ai khác tải được. Không chặn được chụp màn hình hay sao chép.
- **Vuốt để trả lời**: kéo một tin sang phải.
- **Chọn nhiều tin**: nhấn giữ một tin → Chọn nhiều tin, rồi chạm các tin khác. Tối đa 30 tin; sao chép, chuyển tiếp (mỗi tin vẫn là một tin riêng), hoặc thu hồi khi tất cả là tin của mình.
- **Đến một ngày**: trong trang tìm tin nhắn của cuộc trò chuyện, chọn ngày trên lịch để nhảy tới tin đầu tiên từ ngày đó.
- **Cảm xúc**: nhấn giữ một tin, chọn một trong 6 cảm xúc ở trên hoặc dấu + để có thêm. Danh sách có ở cả `private.react` và `src/pages/room/panel.rs`: thêm thì thêm ở cả hai. App bản cũ chỉ hiện 6 cảm xúc đầu. Trong nhóm, "Xem cảm xúc" cho biết ai đã thả gì.
- **Ghim tin nhắn**: nhấn giữ một tin → Ghim. Tối đa 50 tin mỗi cuộc trò chuyện; trong nhóm, chỉ ai được sửa nhóm mới ghim được. Thanh trên cùng hiện tin ghim sau cùng, chạm thì nhảy tới tin đó và thanh chuyển sang tin ghim trước nó; "Xem … tin" mở cả danh sách. `conversations.pinned_id` luôn là tin ghim sau cùng, cho app bản cũ chỉ biết một tin ghim.
- **Xóa cuộc trò chuyện hai người** (Chi tiết, hoặc nhấn giữ trong danh sách):
  - **Chỉ ở phía tôi**: tin ẩn với người xóa trên mọi thiết bị của họ, người kia vẫn thấy và không được báo. Tin mới đưa cuộc trò chuyện trở lại danh sách, không kèm tin cũ.
  - **Ở cả hai phía** cần người kia đồng ý. Phía người xin mất ngay; người kia đồng ý thì mọi tin nhắn bị xóa hẳn khỏi máy chủ, từ chối thì chỉ mất ở phía người xin. Cả hai cùng xin cũng là đồng ý.
  - **Khôi phục**: người đã xóa ở phía mình nhờ người kia, họ đồng ý thì tin hiện lại. Tìm tên người đó hoặc mở từ trang cá nhân để vào lại cuộc trò chuyện. Tin đã xóa ở cả hai phía thì không lấy lại được.
  - Bị từ chối thì sau một ngày mới xin lại được điều đó. Không xin được người đã chặn (hoặc chặn mình), người lạ chưa trả lời, hay tài khoản đã xóa. Yêu cầu hiện trong danh sách và đầu cuộc trò chuyện, không có thông báo đẩy. App bản cũ không hiện yêu cầu.
- **Ghim, lưu trữ trò chuyện**: nhấn giữ một dòng trong danh sách. Riêng của từng người, giống nhau trên mọi thiết bị. Tin mới không tự đưa cuộc trò chuyện ra khỏi lưu trữ.
- **Nhãn**: nhấn giữ một cuộc trò chuyện → Gắn nhãn. Tối đa 20 nhãn, mỗi nhãn có tên và màu; một cuộc trò chuyện mang được nhiều nhãn. Mỗi nhãn là một nút lọc ở đầu danh sách, nút cuối hàng để sửa và xóa nhãn. Riêng của từng người, giống nhau trên mọi thiết bị. Code ở `src/labels.rs`.
- **Đánh dấu chưa đọc**: nhấn giữ một cuộc trò chuyện. Dấu mất khi mở cuộc trò chuyện hoặc đọc tin mới; người kia không biết, và "đã xem" không đổi.
- **Trò chuyện ẩn**: nhấn giữ một cuộc trò chuyện → Ẩn trò chuyện; lần đầu phải đặt mã PIN 6 số, dùng chung cho mọi trò chuyện ẩn trên mọi thiết bị. Mở ở tab Tài khoản → Trò chuyện ẩn. Cuộc trò chuyện ẩn không có trong danh sách, tìm kiếm, nhãn, danh sách chuyển tiếp và số tin chưa đọc; mở từ thông báo hay từ trang bạn bè cũng phải qua mã PIN. Thông báo chỉ ghi "Bạn có tin nhắn mới", cuộc gọi không ghi tên. Khóa lại khi rời các trang đó, hoặc khi app khuất quá 1 phút. Sai 5 lần liền thì chờ 10 phút. Quên mã PIN thì xác nhận bằng mật khẩu (hoặc Google) rồi đặt mã mới. Máy chủ giữ mã PIN đã băm; tin nhắn không được mã hóa thêm, nên mã PIN chỉ ngăn người cầm điện thoại đang mở khóa. App bản cũ vẫn hiện các cuộc trò chuyện này. Code ở `src/hidden.rs`.
- **Đánh dấu sao**: nhấn giữ một tin → Đánh dấu sao. Xem lại ở tab Tài khoản → Tin đánh dấu sao; chạm một tin thì nhảy tới chỗ của nó. Tối đa 500 tin, chỉ mình thấy, giống nhau trên mọi thiết bị. Tin bị thu hồi, tự xóa, hoặc trong nhóm đã rời thì không còn ở đó. Nhãn, trò chuyện ẩn và dấu sao được tải trong một yêu cầu (`my_marks`, `src/stars.rs`).
- **Bản nháp** chỉ nằm trên máy đang dùng.
- **Tin nhắn nhanh** (tab Tài khoản → Tin nhắn nhanh): mỗi tin có một tên ngắn viết liền. Trong ô nhập, gõ `/` rồi chọn để điền sẵn, sửa tiếp được trước khi gửi. Tối đa 50 tin, chỉ mình thấy, giống nhau trên mọi thiết bị; máy chủ mã hóa nội dung như tin nhắn. Code ở `src/quick.rs`.
- **Bộ nhớ** (Tài khoản → Bộ nhớ): ảnh, video và tệp của tin nhắn đang chiếm bao nhiêu trên máy, xóa từng loại, và mức giữ tối đa (200 MB nếu không đổi). Tệp của tin chưa gửi không bị xóa; tệp đã xóa được tải lại khi xem.
- **Sinh nhật** (Hồ sơ → Sinh nhật): ngày và tháng, không có năm. Chỉ bạn bè thấy (`private.birthdays`); từ 7 ngày trước, tab Bạn bè nhắc và chạm vào thì mở cuộc trò chuyện. Không có thông báo đẩy. Sinh 29/2 thì năm thường tính là 28/2.
- **Nhắc tên** (trong nhóm): gõ `@` rồi chọn người, hoặc "Tất cả". Người được nhắc vẫn nhận thông báo khi đã tắt thông báo của nhóm đó, trừ khi họ tắt mọi thông báo.
- **Gửi vị trí** (nút + → Vị trí): gửi nơi đang đứng, một lần, không theo dõi. Lần đầu máy hỏi quyền vị trí chính xác; chỉ cho vị trí gần đúng thì gửi vị trí gần đúng. Tin là chữ kèm link Google Maps, app hiện thành thẻ.
- **Danh thiếp** (nút + → Danh thiếp): gửi thẻ của mình hoặc của một người bạn; chạm vào thẻ thì mở trang của người đó. Thẻ ghi tên họ tự đặt, không phải biệt danh. Tin là chữ kèm link như mã QR. Định dạng của cả hai ở `src/chat/cards.rs`; `private.line` ở máy chủ cũng biết chúng.
- **Ảnh xem một lần** (nút + → chọn một ảnh → Xem một lần): người nhận mở được đúng một lần; đóng trang là file bị xóa khỏi máy. Máy chủ chỉ cho tải file trong 5 phút sau khi mở (`private.open_once`, `private.can_read_file`), nên app bản cũ không xem được. Không chuyển tiếp hay lưu lại được, không có trong danh sách ảnh; người gửi thấy "Đã xem". Tin tự xóa sau tối đa 14 ngày. App không chặn chụp màn hình.
- **Gửi không thông báo**: gõ tin rồi nhấn giữ nút gửi. Người nhận không có thông báo, kể cả khi được nhắc tên, nhưng tin vẫn hiện và vẫn tính là chưa đọc. Ảnh, video đã chọn trong khay ảnh được gửi cùng, cũng không thông báo.
- **Xuất cuộc trò chuyện** (Chi tiết): các tin (50 000 tin mới nhất) thành một file chữ trong mục Tải xuống; ảnh và file chỉ ghi tên, không kèm theo. File không được mã hóa, app hỏi trước. Cần Android 10 trở lên (`Export.java`).
- **Hẹn giờ gửi**: tin chữ, xa nhất một năm, tối đa 100 tin đang chờ mỗi người. Máy chủ gửi (`pg_cron`, mỗi phút) nên app không cần mở. Đến giờ mà người gửi không còn quyền nhắn thì tin không được gửi. Lặp lại được hằng ngày, tuần, tháng, năm (theo lịch Việt Nam, tính từ lần đầu; lần nào lỡ thì chỉ gửi bù một lần) cho đến khi hủy; dùng cho lời nhắc trong nhóm hoặc của riêng mình.
- **Nhắc hẹn**: tin tự gửi cho mình trong Tin nhắn đã lưu, có thông báo. Đặt từ nút + trong Tin nhắn đã lưu hoặc "Nhắc tôi" khi nhấn giữ một tin.
- **Link mời nhóm** (Chi tiết nhóm → Link mời): kèm mã QR; đặt được hạn, số người và bắt buộc duyệt. Mỗi nhóm một link, tạo link mới thì link cũ hết dùng được. Chỉ trưởng, phó nhóm tạo và hủy; ai được thêm người thì xem và gửi được. Người từng bị xóa khỏi nhóm luôn phải chờ duyệt. Link là địa chỉ của Edge Function `join`, function này chỉ chuyển trình duyệt sang `chatwave://join/<mã>`; đổi mã app thì sửa cả ở đó.
- **Ai đã xem**: nhấn giữ tin của mình trong nhóm. Chỉ tính người đã ở trong nhóm lúc tin được gửi.
- **Sticker**: tin sticker mang tên hình, nội dung là emoji tương ứng (sticker người dùng đăng thì là chữ "Sticker") để thông báo và app bản cũ vẫn hiện được. App đi kèm một bộ, "Cơ bản" (30 hình ở `assets/stickers/`, danh sách ở `src/stickers/basic.rs`); các bộ khác nằm trên máy chủ. Người nhận không cần có bộ đó: app tải riêng hình trong tin, không tải được thì hiện nội dung. Không đổi tên hình đã phát hành; tên chỉ gồm chữ thường, số và gạch nối, tối đa 36 ký tự (database kiểm tra). Hình của Wave là Fluent Emoji 3D của Microsoft (giấy phép MIT). Bảng sticker và emoji nằm dưới ô nhập, thay chỗ bàn phím: chạm ô nhập thì bảng đóng.
  - Bảng là một danh sách liền: Gần đây, Cơ bản, rồi từng bộ đã tải, mỗi bộ có tên ở trên. Dải biểu tượng đánh dấu bộ đang xem; chạm một biểu tượng thì nhảy tới bộ đó.
  - Nhấn giữ một sticker để xem lớn, rồi Gửi hoặc Xem bộ (bộ "Cơ bản" không có trang riêng).
  - Khi ô nhập chỉ có emoji, một hàng sticker giống emoji đó hiện ngay trên ô nhập, lấy từ các bộ có trên máy. Chạm thì gửi sticker thay cho emoji.
- **Kho sticker** (nút mặt cười → Kho sticker): các bộ trên máy chủ, miễn phí, tìm được theo tên. "Tải về" thì bộ hiện trong bảng sticker và mọi hình được tải về máy; "Bỏ" thì ẩn đi. Bộ đã tải đi theo tài khoản, có trên mọi thiết bị, tối đa 100 bộ. Mục "Gần đây" giữ 20 sticker vừa gửi, chỉ trên máy này. Nhấn giữ một tin sticker thuộc bộ chưa tải → Xem bộ sticker để mở bộ đó. Đăng xuất thì xóa hết hình trên máy.
  - **Đăng bộ của mình** (Kho sticker → Đăng bộ sticker của bạn): 3 đến 30 hình, chọn từ sticker tự tạo hoặc ảnh trong máy. Bộ hiện ngay cho mọi người, kèm tên người đăng; không có bước duyệt trước. Tối đa 20 bộ mỗi người, 10 bộ mỗi ngày.
  - Gỡ một bộ khỏi kho thì người đã tải vẫn giữ và tin đã gửi vẫn hiện hình. Xóa tài khoản thì hình bị xóa hẳn. Không thấy bộ của người mình chặn hoặc chặn mình.
  - 5 người báo cáo một bộ thì bộ tự ẩn khỏi kho, chờ xem xét (xem Xử lý báo cáo).
  - Hình nằm trong bucket công khai `stickers`: ai có đường dẫn cũng tải được. Ảnh gốc của sticker tự tạo vẫn riêng tư; bộ đăng lên dùng bản sao.
  - Cài cho một project mới, trước khi phát hành app: chạy migration `20261231010000_sticker_store.sql`, rồi `node supabase/setup-stickers.mjs` để đưa các hình ở `supabase/stickers/` lên (`--check` chỉ kiểm tra). Thêm bộ của Wave: hình WebP vào thư mục đó, một migration thêm dòng vào `private.sticker_packs` và `private.pack_stickers`, rồi chạy lại script; không cần ra bản app mới.
  - 8 bộ của Wave do họa sĩ khác vẽ (migration `20261231020000_more_sticker_packs.sql`, 224 hình, hai bộ hình động của Google và một bộ pixel động). Tác giả và giấy phép ở `supabase/stickers/CREDITS.md`. Trang của bộ hiện tác giả, nguồn và giấy phép, lấy từ `src/stickers/credits.rs`; năm bộ bắt buộc phải ghi. Thêm bộ mới của người khác vẽ thì thêm vào cả hai file, và cần ra bản app mới để phần ghi nguồn hiện ra. Với bộ mới, chạy script trước rồi mới chạy migration, để kho không có bộ thiếu hình.
- **Sticker tự tạo** (nút mặt cười → Của tôi → dấu cộng): chọn ảnh, cắt vuông, tròn, trái tim hoặc giữ cả ảnh, phóng to, thêm viền trắng. App không tự xóa nền: ảnh PNG đã xóa nền thì giữ "Cả ảnh". Tối đa 100 sticker mỗi người, có trên mọi thiết bị của họ; nhấn giữ để xóa. Nhấn giữ sticker người khác gửi để thêm vào bộ của mình. Ảnh nằm ở `chat-media/<người dùng>/<sticker>`, chỉ chủ đọc được; mỗi tin gửi đi là một bản sao, nên xóa sticker không mất tin cũ. Tin mang tên file `wave-sticker.png` (hằng `STICKER` trong `src/supabase/db.rs` và trong SQL): app bản cũ hiện thành ảnh. Vẽ sticker ở `src/stickers/make.rs`.
- **Biệt danh**: đặt trong trang chi tiết của một người; chỉ mình thấy, giống nhau trên mọi thiết bị.
- **Khóa ứng dụng** (Tài khoản → Khóa ứng dụng): mã PIN 6 số, chỉ trên máy này; mở được bằng vân tay hoặc khóa máy của Android. Khóa khi mở app lại từ đầu, hoặc khi rời app quá thời gian đã chọn. Sai từ lần thứ 5 phải chờ, mỗi lần sai chờ gấp đôi. Quên PIN thì đăng xuất rồi đăng nhập lại. Khóa chặn người cầm máy đang mở; nó không mã hóa dữ liệu của app, và không ẩn cuộc gọi đến.
- **Ẩn nội dung thông báo** (cùng trang Khóa ứng dụng): thông báo chỉ ghi "Bạn có tin nhắn mới". Riêng từng máy. Máy chủ bỏ tên và nội dung trước khi gửi, nên Google cũng không nhận được.
- **Trả lời, "Đã đọc" ngay trên thông báo**: không cần mở app. Máy đang khóa thì phải mở khóa mới trả lời được (Android 12 trở lên). Thông báo mang một khóa chỉ dùng cho tin đó, trong 7 ngày, và hết dùng được khi người nhận đã đăng xuất mọi thiết bị.
- **Báo cáo** người, tin nhắn hoặc bộ sticker: nhấn giữ tin, trang chi tiết của một người, hoặc trang của bộ sticker. Tối đa 20 báo cáo mỗi ngày. Bản sao của tin bị báo cáo được giữ 180 ngày, kể cả khi tin bị thu hồi.
- **Mã QR của tôi** (tab Bạn bè): quét bằng camera của điện thoại thì mở trang kết bạn. Mã theo tên người dùng, nên đổi tên người dùng thì mã cũ hết dùng được.
- **Tìm quanh đây** (tab Bạn bè, chỉ Android): xem ai trong 20 km cũng tìm trong một giờ qua, rồi kết bạn. Muốn thấy người khác thì mình cũng phải hiện ra: tên, ảnh và khoảng cách ước chừng, trong 1 giờ kể từ lần tìm cuối. Mở trang không làm mình hiện ra, bấm nút mới hiện. "Ẩn tôi" hoặc đăng xuất thì ẩn ngay.
  - App chỉ xin quyền vị trí **gần đúng** và làm tròn về ô khoảng 1 km trước khi gửi. Máy chủ chỉ lưu ô đó, xóa sau 1 giờ (`pg_cron`), và chỉ báo khoảng cách làm tròn, không dưới 2 km: đo từ nhiều phía cũng không ra được nhà ai.
  - Hai người chặn nhau không thấy nhau. Tối đa 40 lần tìm mỗi ngày, để không ai dùng vị trí giả quét cả nước. Đổi các số này ở `private.people_nearby` và `private.look_around`; đổi thời gian hiện thì sửa cả `SHOWN_MS` trong `src/pages/friends/nearby.rs`.
  - Vị trí lấy thẳng từ Android (`android/java/com/chatwave/app/Place.java`), không cần dịch vụ Google. Lên Google Play thì khai "Approximate location" trong mục Data safety.
- **Tin nhắn từ người lạ**: người chưa kết bạn cũng nhắn được cho nhau, từ nút Nhắn tin ở trang cá nhân. Người nhận thấy tin trong mục riêng ở đầu danh sách trò chuyện, không có thông báo và không cộng vào số trên tab. Phải bấm "Chấp nhận" mới trả lời được; kết bạn cũng là chấp nhận. Từ đó là cuộc trò chuyện bình thường, kể cả khi sau này xóa bạn. Người gửi không biết tin đã được xem cho tới lúc đó. Trong mục này, nhấn giữ một dòng để chấp nhận, báo cáo hoặc chặn.
  - Hai nút bật tắt ở Tài khoản → Quyền riêng tư, giống nhau trên mọi thiết bị: **Người lạ nhắn tin cho bạn** (mặc định bật) và **Người lạ gọi cho bạn** (mặc định tắt: chuông khó bỏ qua hơn tin nhắn, và gọi thẳng làm hai bên biết IP của nhau). Tắt cũng chặn người lạ đang chờ trả lời; ai đã được chấp nhận hoặc trả lời thì không bị ảnh hưởng, muốn dừng thì chặn.
  - Mỗi người nhắn được cho tối đa 20 người lạ mỗi ngày mà chưa ai trả lời. Đổi số này ở `private.start_direct_chat`. App bản cũ hiện các tin này lẫn trong danh sách chính; trả lời là chấp nhận.
- **Chặn người dùng**: Tài khoản → Quyền riêng tư → Chặn một người, rồi chọn trong bạn bè, lời mời kết bạn, hoặc tìm theo tên người dùng hay số điện thoại. Cũng chặn được từ trang cá nhân, Chi tiết của cuộc trò chuyện, tin nhắn từ người lạ và sau khi báo cáo. Quyền riêng tư liệt kê người đã chặn, mỗi người có nút Bỏ chặn.
  - Chặn có hiệu lực hai chiều, do database giữ: không nhắn tin, gọi hay kết bạn với nhau được, và hết là bạn bè. Tin cũ vẫn còn. Trong phòng chat, người chặn thấy nút Bỏ chặn thay cho ô soạn tin. Người bị chặn không được báo, nhưng tin của họ không gửi được. Bỏ chặn không tự kết bạn lại. Trong nhóm chung, hai người vẫn thấy tin của nhau.
- **Tốc độ tin thoại**: 1x, 1,5x, 2x; hiện khi tin đang phát.
- **Xem trước liên kết**: Edge Function `link-preview` tải trang và trả về tiêu đề, mô tả. Trang web đó không biết ai đọc tin, nhưng máy chủ biết địa chỉ được hỏi. Function không gọi vào địa chỉ mạng nội bộ.

## Bảng tin và trang cá nhân

- **Bảng tin** (tab thứ hai): bài của mình và của mọi bạn bè, mới nhất ở trên, 20 bài mỗi lần. Người lạ không thấy bài của nhau. Bấm tên người đăng để mở trang của họ.
- **Trang cá nhân** của một người chỉ có bài của họ. Mở từ tab Tài khoản (trang của mình), hoặc bấm một người trong tab Bạn bè, hoặc trang chi tiết của cuộc trò chuyện với họ.
- Đầu trang có ảnh bìa, ảnh đại diện, tên, và lần hoạt động gần nhất của bạn bè. Dưới đó là các nút: Nhắn tin, Gọi, Gọi video với bạn bè; Nhắn tin cùng với Kết bạn, Đồng ý hay Hủy lời mời với người lạ; Bỏ chặn với người đã chặn. **Thêm** có biệt danh và thiết lập trò chuyện, báo cáo, xóa bạn, chặn. Trang của mình có Sửa hồ sơ và Mã QR.
- **Giới thiệu** (tối đa 150 ký tự) và **ảnh bìa**: như tên và ảnh đại diện, mọi người đã đăng nhập đều xem được, kể cả người lạ. Ảnh bìa nằm ở `avatars/<người dùng>/<mã>`, là bucket công khai: ai có địa chỉ của ảnh thì mở được.
- **Khoảnh khắc** (hàng khuôn mặt trên cùng của bảng tin): chữ trên nền màu, hoặc một ảnh kèm chữ (tối đa 500 ký tự), chỉ bạn bè thấy và mất sau 24 giờ (`private.moments`). Tối đa 30 cái trong 24 giờ. Vòng màu là có cái chưa xem. Mỗi cái hiện 6 giây rồi tự sang cái sau; chạm bên trái để lùi, bên phải để tiến. Người đăng biết ai đã xem; người xem không biết số lượt. Báo cáo được như bài đăng. Chưa có: video, chọn ai được xem, thả tim.
- **Ảnh nhanh** (thẻ dưới hàng khoảnh khắc): chụp ngay trong app, hoặc chọn ảnh có sẵn, thêm tối đa 100 ký tự, gửi cho mọi bạn bè hoặc vài người. Khác khoảnh khắc: mỗi người nhận xem **một lần**, trong vòng 24 giờ, người gửi giữ ảnh của mình đến khi xóa (`private.snaps`); và ai được nhận thì chốt lúc gửi (`private.snap_people`): kết bạn sau không thấy ảnh cũ, hết là bạn thì không xem được nữa. Tối đa 50 ảnh trong 24 giờ.
  - **Xem một lần**: ảnh đã xem thì mất khi đóng trang xem: khỏi xấp, lưới, Bảng tin, widget, và file bị xóa khỏi máy. Trang còn mở thì vẫn vuốt lại được. Máy chủ còn cho tải ảnh trong 5 phút sau khi xem (`private.snap_is_open`), như tin xem một lần. Lưới che ảnh chưa xem; hình nhỏ ở xấp và widget thì không che và không tính là đã xem. Xem lúc mất mạng thì app báo lại cho máy chủ ở lần làm mới sau; nếu app bị tắt trước đó, ảnh còn hiện thêm một lần. Trang xem chặn chụp và quay màn hình (`FLAG_SECURE`); máy khác vẫn chụp lại được. Máy khác của cùng tài khoản cập nhật khi tải lại danh sách.
  - **Hết hạn**: ảnh không xem trong 24 giờ thì mất với người nhận: khỏi danh sách, không tải được, không thả cảm xúc hay báo cáo được; thông báo và widget cũng bỏ ảnh đó. Người gửi vẫn giữ. Ảnh đang mở đúng lúc hết giờ thì vẫn xem tiếp được.
  - Lần tải đầu lấy mọi ảnh của 24 giờ qua (tối đa 200), nên ảnh bạn bè chưa xem không bị ảnh của chính mình đẩy khỏi danh sách. Cũ hơn thì mỗi lần 30 ảnh.
  - **Thông báo khi có người thả cảm xúc**: người gửi được báo một lần cho mỗi người ở mỗi ảnh; đổi hay thả lại thì không báo nữa (`private.snap_people.told`). Mỗi ảnh một thông báo, cái sau thay cái trước và ghi cùng bao nhiêu người khác; bấm để mở ảnh đó. Trong giờ yên lặng thì không báo; máy ẩn nội dung thông báo thì không ghi tên và cảm xúc.
  - **Gửi** (`src/snaps/leaving.rs`): bấm Gửi thì trang chụp đóng ngay, ảnh tự đi. Một dòng dưới đầu trang cho **Hoàn tác** trong 5 giây: trong lúc đó ảnh đã tải lên nhưng máy chủ chưa được báo, nên chưa ai thấy; hoàn tác thì ảnh và lời trở lại trang chụp để sửa hoặc bỏ. Rời app thì hết chờ, gửi luôn. Mất mạng hay máy chủ bận thì ảnh tự gửi lại mỗi 5 giây như tin nhắn, bỏ được bằng dấu X; máy chủ từ chối (hoặc lỗi 5 lần liền) thì có "Thử lại". App bị tắt giữa chừng thì gửi tiếp ở lần mở sau.
  - Người nhận chọn lần trước được nhớ trên máy (đăng xuất thì xóa; những người đó không còn là bạn thì phải chọn lại, không tự thành mọi bạn bè), và cả trang chụp lẫn nút gửi luôn ghi gửi cho ai. Bấm chụp khi camera chưa kịp mở thì chụp ngay khi nó mở. Chụp xong luôn có bước xem lại trước khi gửi.
  - Trang xem: các ảnh xếp thành một xấp, ảnh của bạn bè trước (mới nhất trên cùng), rồi đến ảnh của mình; vài ảnh sau ló ra bên dưới. Vuốt ảnh trên sang trái (hoặc chạm) để lật sang ảnh cũ hơn, vuốt sang phải để đưa ảnh vừa lật trở lại. Nút ô vuông xem tất cả dạng lưới. Người nhận thả emoji: 6 cái hay dùng, hoặc nút "+" để chọn cái khác; emoji bay lên trên ảnh (trừ khi máy tắt hiệu ứng), chạm lại để gỡ. Hoặc trả lời: ảnh được gửi vào cuộc trò chuyện riêng của hai người, rồi đến câu trả lời trích ảnh đó. Vì vậy ảnh đã trả lời thì còn lại trong cuộc trò chuyện, dù trong Ảnh nhanh chỉ xem một lần. Ảnh chưa tải được về máy thì chỉ gửi chữ, ghi giờ gửi và lời của ảnh. Khi chưa viết gì, nút bên cạnh ô trả lời là máy ảnh (**Chụp đáp lại**): ảnh chụp chỉ gửi cho người đó. Người gửi biết ai đã xem và thả gì; người nhận không biết ai khác cũng nhận. Báo cáo được như bài đăng. Số trên tab Bảng tin là số ảnh chưa xem. Chỉ tính là đã xem khi ảnh dừng trên màn hình 0,3 giây. Ảnh mới đến không đẩy ảnh đang xem đi, và không làm mất câu trả lời đang viết.
  - Hai lối vào: thẻ ở Bảng tin (xấp nhỏ, tối đa 3 ảnh mới nhất của bạn bè), và xấp 2 ảnh ló ra ở mép phải, góc dưới tab Trò chuyện. Bấm xấp đó để xem, kéo sang phải để cất: ở mép chỉ còn một mẩu nhỏ có mũi tên, chạm vào là xấp hiện lại. Nó cũng tự hiện lại khi có ảnh mới hơn hoặc khi mở lại app. Hết ảnh chưa xem thì chỗ đó là một ô có hình máy ảnh, bấm là mở camera; từ đó có nút sang các ảnh đã có. Đang tìm kiếm thì ẩn.
  - **Widget màn hình chính** (`SnapWidget.java`): ảnh mới nhất bạn bè gửi mà mình chưa xem, tên và lời kèm; bấm để mở. Thêm bằng nút trong app, hoặc từ danh sách widget của máy. Ảnh mới đến qua thông báo đẩy nên widget đổi cả khi app đóng (`Snaps.java`); không có thông báo đẩy thì đổi khi mở app. Trong giờ yên lặng, widget vẫn đổi nhưng không có thông báo.
  - Máy bật ẩn nội dung thông báo thì widget không hiện ảnh. Đăng xuất thì widget trống.
  - Thông báo đẩy mang theo một địa chỉ của ảnh mở được mà không cần đăng nhập, hết hạn sau 24 giờ: ai có địa chỉ đó thì xem được ảnh trong thời gian ấy.
  - Chưa có quyền camera thì mỗi lần mở trang chụp đều hỏi lại (xem Xin quyền). Camera là một trang web trong app (`src/pages/snaps/page.html`), như video tròn; ảnh vuông, cạnh tối đa 1080 pixel. Chưa có: video, đèn flash, phóng to, lọc theo người, thông báo khi có người thả emoji.
- Hai mục **Bài đăng** và **Ảnh**: mục Ảnh gom ảnh trong các bài đã tải, bấm "Xem ảnh cũ hơn" để tải thêm.
- **Bài đăng**: chữ (tối đa 5000 ký tự) và tối đa 10 ảnh. Cho mọi bạn bè, hoặc chỉ mình xem. Sửa được chữ và người xem, không sửa được ảnh. Ảnh hiện trọn vẹn trong bài, theo đúng tỉ lệ; chỉ ảnh dài hoặc rộng quá 5 lần mới bị cắt bớt.
- Bạn bè thích và bình luận được. Bình luận xóa được bởi người viết hoặc chủ bài; hiện 200 bình luận gần nhất. Hai người chặn nhau không thấy bình luận của nhau.
- Hết là bạn bè thì không xem được nữa, kể cả ảnh. Máy đã tải ảnh về thì vẫn còn bản lưu của ảnh đó. Người đã mở ảnh trước đó còn tải lại được trong ít lâu, bằng đúng phiên đăng nhập ấy, vì CDN của Supabase giữ bản đệm riêng cho họ.
- Chữ của bài và bình luận được mã hóa khi lưu, cùng khóa `message_key` với tin nhắn; ảnh thì không. Ảnh nằm ở `chat-media/<người đăng>/<ảnh>`.
- Chưa có: bài công khai cho người lạ, đăng lại bài của người khác, thông báo khi có người thích hay bình luận, video. Bảng tin tải lại mỗi lần mở tab; kéo xuống để tải lại ngay.

## Xử lý báo cáo

Xem trong SQL Editor, không có trang quản trị:

```sql
select * from private.open_reports;
update private.reports set handled_at = now() where id = 1;  -- đã xử lý
```

Bài đăng và bình luận bị báo cáo cũng ở đây: cột `note` ghi loại, `message` là nội dung lúc bị báo cáo, `message_id` là mã của bài hoặc bình luận.

Bộ sticker bị báo cáo: `message_id` là mã của bộ, `attachment` liệt kê các hình (dashboard → Storage → `stickers`). Đủ 5 người báo cáo thì bộ tự ẩn khỏi kho:

```sql
select * from private.hidden_packs;
update private.sticker_packs set hidden_at = null where id = '<mã>';  -- cho hiện lại; đánh dấu các báo cáo là đã xử lý trước
update private.sticker_packs set hidden_at = now() where id = '<mã>'; -- ẩn ngay, không chờ đủ 5 người
```

Hình vi phạm thì xóa cả file trong bucket `stickers`: ẩn bộ không gỡ được hình khỏi máy của người đã tải hay tin đã gửi.

Khóa một tài khoản: dashboard → Authentication → Users → Ban user. Google Play yêu cầu báo cáo được xem xét, nên cần có người xem đều đặn.

## Trang web

`docs/` có chính sách quyền riêng tư và trang xóa tài khoản, hai thứ Google Play yêu cầu. Đưa lên bằng GitHub Pages: Settings → Pages → Deploy from a branch → `master`, `/docs`. Trước đó điền email liên hệ vào `CONTACT` và tên người hoặc tổ chức chịu trách nhiệm vào `OPERATOR`, trong `docs/config.js`. Đổi project Supabase thì sửa cả địa chỉ và publishable key ở file đó. Thu thập thêm dữ liệu gì thì sửa `docs/privacy.html`.

## Cấu trúc

| Đường dẫn | Nội dung |
|---|---|
| `src/supabase/` | HTTP, auth, database, realtime (WebSocket) |
| `src/session.rs` | Phiên đăng nhập, refresh token |
| `src/chat.rs`, `src/chat/thread.rs` | Hội thoại, nhóm, outbox, đồng bộ sau khi mất mạng |
| `src/chat/cache.rs` | Bản lưu trên máy: danh sách, tin gần đây, tin chưa gửi |
| `src/chat/drafts.rs`, `src/chat/expiry.rs`, `src/chat/clear.rs` | Bản nháp; bỏ tin đã tự xóa; xóa và khôi phục cuộc trò chuyện |
| `src/chat/words.rs`, `src/chat/later.rs` | Nhắc tên và liên kết trong tin; tin hẹn giờ |
| `src/secret.rs`, `src/secret/seal.rs`, `src/chat/rows.rs`, `src/pages/secret.rs` | Trò chuyện bí mật: khóa, mã hóa, mở tin từ server, màn hình |
| `src/preview.rs`, `supabase/functions/link-preview/` | Xem trước liên kết |
| `src/google.rs`, `src/google/` | Đăng nhập bằng Google: mở trình duyệt, nhận link quay về |
| `src/supabase/factors.rs`, `src/pages/two_step.rs`, `src/pages/enter_code.rs`, `src/pages/proof.rs` | Xác minh hai bước; xác nhận lại đó là chủ tài khoản |
| `src/push.rs`, `src/push/android.rs` | Đăng ký thiết bị, mở phòng từ thông báo |
| `src/chat_head.rs`, `src/chat_head/`, `android/java/…/ChatHead*.java` | Bong bóng chat |
| `src/sounds.rs`, `src/sounds/`, `android/make-sounds.mjs` | Âm thanh tin nhắn và cuộc gọi: lựa chọn, tạo file âm |
| `supabase/functions/push/` | Gửi thông báo qua Firebase |
| `android/java/` | Khi app đóng: nhận tin đẩy, đổ chuông, thông báo trả lời được |
| `src/stickers.rs`, `src/stickers/`, `supabase/stickers/` | Sticker: bộ đi kèm, bộ đã tải, hình trên máy, tự tạo; hình của các bộ trên máy chủ |
| `src/report.rs` | Báo cáo người, tin nhắn, bài đăng, bộ sticker |
| `src/posts.rs`, `src/about.rs`, `src/pages/wall.rs`, `src/pages/wall/` | Bảng tin, trang cá nhân: bài đăng, thích, bình luận, giới thiệu, ảnh bìa |
| `docs/` | Trang web: quyền riêng tư, xóa tài khoản |
| `src/call.rs`, `src/call/` | Cuộc gọi: trạng thái, chuông, màn hình, trang WebRTC |
| `src/gallery.rs`, `src/gallery/` | Ảnh và video trên máy, cho khay ảnh |
| `src/fonts.rs`, `src/fonts/` | Phông để viết chữ lên ảnh |
| `src/media.rs`, `src/media/` | File trên máy, tải lên, ghi âm, phát tin thoại |
| `src/invite.rs`, `supabase/functions/join/` | Link và mã QR của nhóm, của người |
| `src/lock.rs`, `src/lock/android.rs` | Khóa ứng dụng: PIN, vân tay |
| `src/share.rs` | Nhận những gì app khác chia sẻ |
| `src/nearby.rs`, `src/nearby/`, `src/pages/friends/nearby.rs` | Tìm quanh đây: vị trí gần đúng của máy, màn hình |
| `src/language.rs`, `src/language/` | Ngôn ngữ: lựa chọn, bảng tiếng Anh, câu do máy chủ viết |
| `src/people.rs` | Bạn bè, lời mời, chặn, ai đang online, ảnh đại diện |
| `src/pages/`, `src/ui.rs` | Các màn hình và control dùng chung |
| `supabase/migrations/` | Bảng, RLS, RPC |

## Quy tắc

- Chỉ bạn bè mới thêm nhau vào nhóm. Người lạ mở được chat mới nếu người kia cho phép (xem Tin nhắn từ người lạ). Chat đã có vẫn dùng được sau khi xóa bạn, trừ khi chặn.
- Nhóm tối đa 200 người. Trưởng nhóm đặt quyền cho thành viên: thêm bạn của mình (mặc định có), nhắn tin (có), sửa tên, ảnh, mô tả và ghim tin (không). Trưởng nhóm và phó nhóm luôn làm được cả ba; phó nhóm xóa được thành viên thường.
- Trưởng nhóm đặt riêng được cho từng thành viên quyền thêm người và quyền sửa nhóm (Chi tiết → Thành viên → Quản lý cạnh tên); quyền riêng thắng quyền chung. Ai có quyền khác quyền chung thì ghi ngay dưới tên trong danh sách. Đặt trùng với quyền chung thì người đó lại theo quyền chung.
- **Thành viên** (Chi tiết nhóm → Thành viên, `src/pages/details/members.rs`): mọi người trong nhóm, trưởng nhóm và phó nhóm ở trên, còn lại xếp theo tên. Mọi thành viên xem được đủ danh sách. Tìm theo tên, biệt danh hoặc tên người dùng, gõ không dấu cũng được. Chạm một người để mở trang của họ; người chưa là bạn có nút kết bạn ngay ở đó. Ai được thêm người thì có nút thêm ở góc trên.
- **Chế độ chậm** (Chi tiết nhóm): thành viên thường chờ 10 giây đến 1 giờ giữa hai tin. Trưởng nhóm và phó nhóm đặt và không phải chờ. Máy chủ giữ quy tắc này (trigger `slow_down`), một album ảnh tính là một tin; ô nhập đếm ngược thời gian còn lại. Gửi sticker, ảnh hay tin thoại khi chưa hết giờ thì tin báo chưa gửi được.
- **Nhật ký nhóm** (Chi tiết nhóm): các dòng về nhóm (ai vào, ai rời, ai đổi gì), mới nhất ở trên. Mọi thành viên xem được, vì chúng vốn nằm trong cuộc trò chuyện.
- **Nhãn thành viên** (Thành viên → Quản lý cạnh tên → Đặt nhãn): tối đa 20 ký tự, do trưởng nhóm hoặc phó nhóm đặt, hiện cạnh tên trong tin nhắn và dưới tên trong danh sách.
- Chỉ trưởng nhóm chọn phó nhóm, chuyển quyền trưởng nhóm, đổi quyền và giải tán nhóm. Giải tán xóa mọi tin nhắn với tất cả mọi người.
- Người mới vào nhóm (được thêm hoặc qua link mời) đọc và tìm được mọi tin cũ của nhóm, trừ tin đã thu hồi hoặc đã hết hạn; tin cũ không tính là chưa đọc và không báo thông báo. Trưởng nhóm rời đi thì phó nhóm vào sớm nhất lên thay; không có phó nhóm thì thành viên vào sớm nhất.
- Thay đổi của nhóm hiện thành một dòng trong cuộc trò chuyện ("Lan đã thêm Minh"); dòng này không báo thông báo và không tính là tin chưa đọc.
- Mọi quy tắc trên do database giữ (RLS và RPC), không phải do app.
- File gửi tối đa 25 MB, chỉ người đọc được tin nhắn mới tải được. Ảnh đại diện tối đa 2 MB, công khai với ai có đường dẫn.
- Tin chưa gửi được lưu trên máy và tự gửi lại đúng thứ tự khi có mạng. Đăng xuất xóa hết dữ liệu trên máy.
- Xóa tài khoản cần vừa nhập mật khẩu hoặc vừa xác nhận bằng Google (10 phút), và xóa luôn mọi tin nhắn người đó đã gửi.
