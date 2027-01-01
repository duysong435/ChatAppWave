# Đóng góp cho Wave

Cảm ơn bạn đã muốn giúp. Issue và pull request viết bằng tiếng Việt hay tiếng Anh đều được. *Issues and pull requests in English are welcome.*

## Bắt đầu

Cần Rust bản stable và Node.js 22 trở lên. Để build cho Android cần thêm Android SDK, NDK và lệnh `nsh` **đúng phiên bản 0.11.0** ([Native Shell](https://nsh.dev)): phiên bản khác sẽ bị từ chối.

```sh
cargo test --lib                          # app chạy headless với server giả: không cần .env, không cần mạng
cargo clippy --lib --tests
node build.mjs nsh run --target android   # cần .env và một project Supabase của bạn
```

Đa số thay đổi làm và kiểm tra được chỉ với hai lệnh đầu. Muốn chạy app thật thì dựng server riêng: xem [Chạy server của riêng bạn](guide/README.md#chạy-server-của-riêng-bạn). Đừng thử nghiệm trên server của Wave.

## Trước khi viết code

- Tính năng lớn: mở issue bàn trước, để khỏi mất công.
- Đọc phần liên quan trong [sổ tay kỹ thuật](guide/README.md): nó ghi cách từng tính năng hoạt động và lý do.
- `CLAUDE.md` ghi luồng dữ liệu, quy ước code, cách thêm màn hình và cách viết migration. Nó viết cho cả người lẫn trợ lý AI.

Những điểm hay bị nhắc nhất:

- Chữ trên giao diện viết bằng tiếng Việt trong `tr!("…")`, kèm bản tiếng Anh ở `src/language/english.rs`; tên, comment, test và commit là tiếng Anh.
- Đừng chạy `cargo fmt` cho cả file: code không theo đúng định dạng đó, diff sẽ lẫn dòng không liên quan.
- Quyền và giới hạn do database giữ (RLS và RPC), không phải do app. Thêm quy tắc thì thêm ở SQL trước.
- Thay đổi database là một file migration mới. Không sửa file đã có.
- Mỗi tính năng có ít nhất một test đi theo thao tác của người dùng, trong `src/tests/`.
- Commit theo dạng `feat: …`, `fix: …`.

## Không đưa lên

- `.env`, khóa service account của Firebase, secret key của Supabase, mật khẩu, keystore.
- Ảnh chụp màn hình có tên, ảnh, số điện thoại hay tin nhắn của người thật.
- Hình, font, âm thanh hoặc code mà giấy phép không cho phân phối lại. Thêm thứ của người khác thì ghi nguồn và giấy phép vào `THIRD_PARTY.md`.

## Giấy phép

Phần bạn đóng góp được phát hành theo cùng giấy phép với Wave, [AGPL-3.0](LICENSE). Bạn vẫn giữ bản quyền phần mình viết.
