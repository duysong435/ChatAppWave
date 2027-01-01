# Wave

App chat cho Android viết bằng Rust trên Native Shell (NSH) 0.11.0, server là Supabase. Tên cũ là ChatWave: tên crate, `com.chatwave.app` và `chatwave://` vẫn giữ, đừng đổi.

`guide/README.md` mô tả từng tính năng, giới hạn và quy tắc sản phẩm. Đọc phần liên quan ở đó trước khi sửa một tính năng. File này chỉ ghi những gì cần để sửa code đúng cách.

## Nền tảng

- Hiện chỉ làm app cho **Android**. Chưa làm app Windows: giao diện Windows sau này sẽ khác Android và được thiết kế riêng.
- Không thêm hay chỉnh giao diện, không sửa lỗi riêng cho Windows, và không cần xem giao diện trên Windows, trừ khi người dùng yêu cầu.
- Code vẫn phải build được trên Windows, vì `cargo check` và test chạy ở đó.

## Lệnh

```sh
cargo check
node build.mjs cargo test --lib                   # headless, server giả, không cần mạng
node build.mjs cargo test --lib tests::invites    # một nhóm test
node build.mjs nsh run --target android           # máy ảo hoặc máy thật
node android/build-java.mjs                       # sau khi sửa android/java/, tạo lại android/chatwave.jar
```

- `build.mjs` xóa các bản build cũ trong `target/` rồi chạy lệnh đứng sau, để ổ đĩa không đầy.
- **Không xóa bản build hiện tại khi chưa có bản mới thay thế.** Chỉ xóa khi code hoặc thư viện đã đổi và bản mới cùng loại đã build xong. `build.mjs` tự giữ đúng quy tắc này; đừng chạy `cargo clean` hay tự xóa `target/`, `.nsh/`.
- Cần `.env` (mẫu: `.env.example`). `build.rs` biên dịch URL và publishable key vào app, và từ chối secret/service_role key.
- Không có `rustfmt.toml` và code không theo đúng `cargo fmt`. Đừng format cả file: diff sẽ lẫn những dòng không liên quan.

## Luồng dữ liệu

```
src/pages/*  →  src/chat.rs, people.rs, call.rs…  →  src/supabase/*  →  RPC, RLS
 (màn hình)       (state toàn cục, đồng bộ)            (HTTP, WebSocket)    (Postgres)
```

- `src/lib.rs`: gốc của app. `SignedIn` khởi động các tác vụ nền (`chat::run()`, `call::run()`…) và ghép `Route` với màn hình.
- `src/nav.rs`: các trang đang mở, xếp chồng trên 4 tab của `pages/home.rs`.
- `src/chat.rs`: hội thoại, tin nhắn, outbox. Tin gửi đi vào outbox và được một worker gửi lần lượt, nên rời trang không làm dở việc gửi.
- `src/supabase/` không biết gì về UI. `db.rs` chứa kiểu dữ liệu và lời gọi RPC, `http.rs` chứa `ApiError` và câu báo lỗi.
- Đồng bộ: database tăng `user_sync.version` của những người liên quan → Realtime báo `Event::Changed` → app tải lại danh sách. Tin nhắn, "đang nhập" và cuộc gọi có sự kiện riêng (`Event` trong `src/supabase/realtime.rs`).

## Quy ước Rust

- State toàn cục là `global::<T>()` trả về `Signal<T>`, nằm riêng trong module của nó; bên ngoài chỉ gọi hàm.
- Dữ liệu của tài khoản phải bị xóa khi đăng xuất: module có state hoặc file mới thì thêm `reset()` và gọi từ `session::clear` hoặc `chat::reset`.
- Đọc signal bằng `.get()`/`.with()` thì được theo dõi. Trong `spawn` và hàm xử lý sự kiện, dùng `get_untracked`/`with_untracked`/`untracked`.
- Tác vụ async của một trang có thể xong sau khi trang đã đóng: ghi kết quả bằng `try_set`. Việc do nút bấm gây ra thì dùng `ui::attempt(busy, error, async { … })`.
- Lấy token bằng `session::token().await?` cho mỗi yêu cầu. Chỉ `session::keep_fresh` được refresh: refresh token dùng một lần, refresh hai nơi cùng lúc là mất phiên.
- Control dùng chung ở `src/ui.rs`: xem ở đó trước khi tự vẽ. Màu lấy từ `theme()` (định nghĩa ở `theme.json`, có cả sáng và tối), không viết mã màu trong trang.
- Icon là Phosphor: thêm SVG vào `src/icons/` và hằng vào `src/icons.rs`. Nút chỉ có icon phải có nhãn (`ui::icon_button`, `ui::round_button`).
- Code riêng cho Android gọi JNI trong file `android.rs` hoặc `*_android.rs`, kèm bản thay thế (`none.rs`, `*_none.rs`) để Windows và test vẫn build được.
- Chữ trên giao diện: viết tiếng Việt trong `tr!("…")` và thêm bản tiếng Anh vào `src/language/english.rs` (xem phần Ngôn ngữ trong `guide/README.md`). Dùng `tr!` thay `format!` khi câu có giá trị. Hằng thì bọc ở nơi hiển thị. Câu tiếng Việt do SQL viết ra thì dịch ở `src/language/server.rs`. Tên, comment, tên test và commit: tiếng Anh. Mỗi file mở đầu bằng `//!` nói nó làm gì; comment giải thích lý do, không kể lại code.
- API của NSH ít tài liệu: đọc mã nguồn trong `~/.cargo/registry/src/*/nsh-core-0.11.0` và `nsh-base-0.11.0`. Đừng đọc nhầm 0.11.1 nếu máy có cả hai. Phiên bản crate phải trùng với lệnh `nsh`; nâng thì nâng cùng lúc.

### Thêm một màn hình

1. File trong `src/pages/`, khai báo và export ở `src/pages/mod.rs`.
2. Biến thể `Route` trong `src/nav.rs`; thêm vào `Route::conversation()` để trang tự đóng khi người dùng rời hội thoại.
3. Nhánh tương ứng trong `pages_stack()` ở `src/lib.rs`.

## Database

Mọi quyền và giới hạn do database giữ (RLS và RPC). Ẩn một nút trong app không phải là phân quyền: thêm quy tắc thì thêm ở SQL trước.

- Thay đổi schema là một file mới `supabase/migrations/<yyyymmddhhmmss>_<ten>.sql`, số lớn hơn file cuối. Không sửa file đã chạy trên production.
- **Không chạy migration hay deploy function lên production khi người dùng chưa đồng ý.** Luôn có `--remote=<project ref>` (ref nằm trong `.mcp.json`); thiếu nó, lệnh chạy vào database local. Chạy `supabase db push --dry-run --remote=…` trước.
- Mẫu RPC: logic ở `private.ten_ham` (`security definer`), và `public.ten_ham` (`security invoker`) chỉ gọi lại nó. Cả hai có `set search_path = ''` và tên đầy đủ schema. Hàm `private` tự kiểm tra người gọi (`private.me()`, `private.is_member()`, `private.own_group()`…).
- Cuối file: `revoke all … from public, anon, authenticated, service_role`, rồi `grant execute … to authenticated` cho những hàm cần thiết.
- Một hàm có thể được định nghĩa lại ở nhiều migration (`list_conversations` hơn 10 lần). Tìm bằng grep và chép từ **bản mới nhất**, nếu không sẽ mất tính năng thêm sau. Đổi cột trả về thì phải `drop function` rồi tạo lại và grant lại.
- Lỗi nghiệp vụ: `raise exception … using errcode = 'CW0xx'`. Mã mới thì thêm câu tiếng Việt vào `ApiError::message()` trong `src/supabase/http.rs`.
- Đổi dữ liệu mà người khác đang xem thì gọi `private.bump(...)` hoặc `private.bump_members(...)`, nếu không app của họ không cập nhật.
- `messages.body` luôn rỗng: trigger mã hóa nội dung vào `messages.sealed`. Đọc bằng `message_text`. Không xóa hay thay khóa `message_key` trong Vault: mất khóa là mất mọi tin.
- Trò chuyện bí mật được mã hóa đầu cuối: trong app, đọc và gửi tin qua `chat::rows`, không gọi thẳng `db`. Tính năng mới cần server đọc nội dung tin thì phải tắt trong đó, ở app (`secret::is`) và ở SQL (`private.is_secret`).
- App bản cũ vẫn dùng chung server: thêm cột hoặc tham số có mặc định, đừng xóa hay đổi nghĩa cái đang có. Phía Rust, trường mới có `#[serde(default)]`, vì bản lưu trên máy từ phiên bản trước cũng không có trường đó.

## Test

- `src/tests.rs` và `src/tests/` chạy app thật trên engine headless: `start(true, &[LIST, FRIENDS, ("POST /rest/v1/rpc/ten_ham", 200, "…")])`, rồi `app.press(…)`, `app.type_text(…)`, `app.wait_for(…)`.
- Mỗi tính năng có ít nhất một test đi theo thao tác của người dùng; lỗi từ server cũng cần test.
- Realtime bị tắt khi test (`cfg!(test)` trong `src/chat.rs`), và server giả không chạy SQL. Test xanh không chứng minh migration đúng: SQL phải được kiểm tra riêng.
- Giao diện, JNI, cuộc gọi và thông báo đẩy phải xem trên Android. Nếu chưa xem được thì nói rõ là chưa.

## Khi làm xong

- Tính năng hoặc quy tắc thay đổi thì cập nhật `guide/README.md`. `README.md` (tiếng Anh) và `README.vi.md` (tiếng Việt) chỉ giới thiệu dự án: sửa khi bảng tính năng hoặc cách chạy thay đổi, và sửa cả hai.
- Chỉ commit, push khi người dùng yêu cầu. Commit theo dạng `feat: …`, `fix: …`.
- Không đưa vào git: `.env`, khóa service account của Firebase, bản sao `message_key`, mật khẩu tài khoản thử.
- Có thể có phiên AI khác cùng sửa thư mục này: xem `git status` trước, không đụng thay đổi không phải của mình.
