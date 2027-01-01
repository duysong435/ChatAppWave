# Bảo mật

## Báo lỗ hổng

Đừng mở issue công khai. Báo riêng qua GitHub: tab **Security** của repo → **Report a vulnerability**.
*Please report vulnerabilities privately through the Security tab, not in a public issue.*

Nên có: lỗi nằm ở đâu, cách làm lại, và kẻ xấu làm được gì với nó. Khi thử, chỉ dùng tài khoản và server của chính bạn; không đọc, sửa hay xóa dữ liệu của người khác, không làm quá tải server.

Chỉ bản mới nhất trên `master` được sửa lỗi.

## Những điều đã biết, không phải lỗ hổng

- **Trò chuyện thường và nhóm không có mã hóa đầu cuối.** Nội dung tin được mã hóa khi lưu, nhưng máy chủ giải mã được để tìm kiếm và gửi thông báo. Ai điều hành server thì đọc được tin.
- **Trò chuyện bí mật có mã hóa đầu cuối, với những giới hạn sau.** Máy chủ biết ai nhắn với ai, lúc nào, dài ngắn cỡ nào, và có thể giữ lại hoặc xóa tin. Không có forward secrecy: ai có mã khôi phục và các tin đã lưu thì đọc được cả tin cũ. Máy chủ có thể đưa khóa giả khi một trò chuyện mới bắt đầu; hai người phát hiện bằng cách so mã an toàn. Khóa và tin đã giải mã nằm trong vùng riêng của app trên máy. Đọc được tin, giả tin của người kia, hay đổi khóa của một trò chuyện đã có mà không cần những thứ trên thì là lỗ hổng: hãy báo.
- **Publishable key của Supabase và khóa Firebase trong repo là công khai.** Chúng nằm trong mọi bản app đã phát hành và không cho quyền gì ngoài những gì RLS cho phép. Cách vượt qua RLS thì là lỗ hổng: hãy báo.
- Tài khoản và mật khẩu TURN được biên dịch vào app, nên ai có app cũng lấy ra được.

Secret key, service_role key, khóa service account và `message_key` không bao giờ được có trong repo. Thấy một cái như vậy thì hãy báo ngay.
