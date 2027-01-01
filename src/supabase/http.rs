//! Requests to Supabase's HTTP API.

use nsh_core::prelude::*;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::config;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ApiError {
    /// No response: offline, DNS, TLS.
    Network,
    /// The server refused. `code` is GoTrue's `error_code` or PostgREST's `code`.
    Refused { status: u16, code: String },
    /// A response of another shape than expected.
    Unexpected,
    /// A file to send is not on this device any more.
    Missing,
}

impl ApiError {
    /// Whether trying the same request again later can succeed.
    pub(crate) fn is_temporary(&self) -> bool {
        match self {
            Self::Network => true,
            Self::Refused { status, .. } => *status >= 500 || matches!(status, 408 | 429),
            Self::Unexpected | Self::Missing => false,
        }
    }

    pub(crate) fn is(&self, expected: &str) -> bool {
        matches!(self, Self::Refused { code, .. } if code == expected)
    }

    /// What to tell the user.
    pub(crate) fn message(&self) -> &'static str {
        match self {
            Self::Network => tr!("Không có kết nối mạng. Thử lại sau."),
            Self::Refused { status, code } => match (code.as_str(), *status) {
                ("invalid_credentials", _) => tr!("Email, số điện thoại hoặc mật khẩu không đúng."),
                ("email_not_confirmed", _) => tr!("Email chưa được xác nhận. Kiểm tra hộp thư."),
                ("phone_not_confirmed", _) => tr!("Số điện thoại chưa được xác nhận."),
                ("user_already_exists" | "email_exists" | "phone_exists", _) => {
                    tr!("Email hoặc số điện thoại này đã có tài khoản.")
                }
                ("phone_provider_disabled", _) => tr!("Máy chủ chưa bật đăng ký bằng số điện thoại."),
                ("sms_send_failed", _) => tr!("Không gửi được SMS đến số này. Thử lại sau."),
                ("over_sms_send_rate_limit", _) => tr!("Vừa gửi mã rồi. Đợi một phút rồi thử lại."),
                ("wrong_password", _) => tr!("Mật khẩu hiện tại không đúng."),
                ("same_password", _) => tr!("Mật khẩu mới phải khác mật khẩu cũ."),
                ("CW007", _) => tr!("Xác nhận lại đó là bạn rồi thử lại."),
                ("no_code", _) => tr!("Nhập mã 6 số trong ứng dụng xác thực, hoặc mã khôi phục 20 số."),
                ("mfa_verification_failed", _) => tr!("Mã không đúng. Nhập mã đang hiện trong ứng dụng xác thực."),
                ("wrong_recovery", _) => tr!("Mã khôi phục không đúng."),
                ("mfa_challenge_expired" | "mfa_ip_address_mismatch", _) => tr!("Mã đã hết hạn. Nhập mã mới."),
                ("mfa_factor_not_found" | "CW039", _) => tr!("Xác minh hai bước đang tắt."),
                ("mfa_totp_enroll_not_enabled" | "mfa_totp_verify_not_enabled", _) => {
                    tr!("Máy chủ chưa bật xác minh hai bước.")
                }
                ("insufficient_aal" | "CW038", _) => tr!("Cần mã xác minh hai bước. Đăng xuất rồi đăng nhập lại."),
                ("otp_expired", _) => tr!("Mã không đúng hoặc đã hết hạn."),
                // Without an SMTP server of its own, Supabase sends e-mail
                // only to the project's team.
                ("email_address_not_authorized", _) => tr!("Máy chủ chưa gửi được email cho địa chỉ này."),
                ("weak_password", _) => tr!("Mật khẩu quá yếu."),
                ("email_address_invalid" | "validation_failed", _) => tr!("Email hoặc số điện thoại không hợp lệ."),
                ("google_denied", _) => tr!("Bạn chưa cho phép đăng nhập bằng Google."),
                ("other_google_account", _) => tr!("Đó là tài khoản Google khác. Chọn đúng tài khoản bạn đang dùng."),
                ("no_browser", _) => tr!("Máy không có trình duyệt để mở trang của Google."),
                ("user_banned", _) => tr!("Tài khoản này đã bị khóa."),
                (
                    "google_failed" | "bad_code_verifier" | "flow_state_not_found" | "flow_state_expired"
                    | "bad_oauth_state" | "bad_oauth_callback" | "provider_disabled" | "unexpected_failure",
                    _,
                ) => tr!("Đăng nhập bằng Google không thành công. Thử lại."),
                ("signup_disabled", _) => tr!("Máy chủ đang tắt đăng ký."),
                // The profile trigger refused it: the username is taken.
                ("23505", 500) => tr!("Tên người dùng đã có người dùng."),
                ("CW001", _) => tr!("Hai bạn cần kết bạn trước."),
                ("CW002", _) => tr!("Không thể kết bạn với người này."),
                ("CW003", _) => tr!("Chỉ trưởng nhóm làm được việc này."),
                ("CW004", _) => tr!("Nhóm đã đủ 200 người."),
                ("CW005", _) => tr!("Không tìm thấy, hoặc bạn không còn quyền."),
                ("CW006", _) => tr!("Bạn có quá nhiều lời mời đang chờ."),
                ("CW008", _) => tr!("Người này đang có cuộc gọi khác."),
                ("CW009", _) => tr!("Trưởng nhóm chưa cho thành viên làm việc này."),
                ("CW010", _) => tr!("Bạn đã tìm quá nhiều số hôm nay. Thử lại vào ngày mai."),
                ("CW011", _) => tr!("Bạn đang có cuộc gọi khác."),
                ("CW012", _) => tr!("Cuộc gọi đã đủ người."),
                ("CW013", _) => tr!("Chỉ sửa được tin trong 48 giờ sau khi gửi."),
                ("CW014", _) => tr!("Bạn có quá nhiều tin đang hẹn giờ. Hủy bớt rồi thử lại."),
                ("CW015", _) => tr!("Link mời đã hết hạn hoặc bị hủy."),
                ("CW016", _) => tr!("Bạn đã gửi quá nhiều báo cáo hôm nay. Thử lại vào ngày mai."),
                ("CW017", _) => tr!("Tên người dùng đã có người dùng. Chọn tên khác."),
                ("CW018", _) => tr!("Bạn đã tìm quanh đây quá nhiều lần hôm nay. Thử lại vào ngày mai."),
                ("CW019", _) => tr!("Bạn có tối đa 100 sticker. Xóa bớt rồi thêm lại."),
                ("CW020", _) => tr!("Người này không nhận tin nhắn từ người lạ. Kết bạn trước rồi nhắn."),
                ("CW021", _) => tr!("Người này không nhận cuộc gọi từ người lạ."),
                ("CW022", _) => tr!("Bạn đã nhắn cho quá nhiều người lạ hôm nay. Thử lại vào ngày mai."),
                ("CW023", _) => tr!("Bạn đã nhập sai quá nhiều lần. Chọn “Tôi không biết mật khẩu”."),
                ("CW024", _) => tr!("Bạn đã đăng quá nhiều bộ sticker. Gỡ bớt, hoặc thử lại vào ngày mai."),
                ("CW025", _) => tr!("Bạn có tối đa 100 bộ sticker. Bỏ bớt rồi tải lại."),
                ("CW026", _) => tr!("Không nhờ được người này. Bạn vẫn xóa được ở phía mình."),
                ("CW027", _) => tr!("Người này vừa từ chối. Thử lại sau một ngày."),
                ("CW028", _) => tr!("Bạn có tối đa 20 nhãn. Xóa bớt rồi tạo lại."),
                ("CW029", _) => tr!("Bạn đã nhập sai quá nhiều lần. Thử lại sau 10 phút."),
                ("CW030", _) => tr!("Bạn chưa đặt mã PIN cho trò chuyện ẩn."),
                ("CW037", _) => tr!("Nhóm đang bật chế độ chậm. Chờ một lát rồi gửi lại."),
                ("CW045", _) => tr!("Trò chuyện bí mật không có tính năng này."),
                ("CW044", _) => tr!("Khóa trò chuyện bí mật của bạn đã đổi trên máy khác. Mở Tài khoản, Trò chuyện bí mật để xem lại."),
                ("CW043", _) => tr!("Chỉ trò chuyện bí mật được với bạn bè."),
                ("CW042", _) => tr!("Người này chưa bật trò chuyện bí mật. Nhờ họ bật trong Tài khoản, Trò chuyện bí mật."),
                ("secret_code", _) => tr!("Mã này không đúng. Mã có 32 chữ và số."),
                ("secret_shut", _) => tr!("Máy này chưa có khóa của cuộc trò chuyện. Nhập mã khôi phục trước."),
                ("secret_other", _) => tr!("Máy chủ không mở đúng cuộc trò chuyện bí mật. Hãy thử lại sau."),
                ("secret_device", _) => tr!("Máy này không lưu được khóa. Có thể đã hết chỗ trống."),
                ("CW041", _) => tr!("Bạn gửi được tối đa 50 ảnh nhanh trong 24 giờ."),
                ("CW040", _) => tr!("Không còn bạn bè nào trong số đã chọn để gửi."),
                ("CW036", _) => tr!("Bạn có tối đa 30 khoảnh khắc trong 24 giờ."),
                ("CW035", _) => tr!("Bạn có tối đa 50 tin nhắn nhanh."),
                ("CW034", _) => tr!("Bạn đã xem ảnh này rồi."),
                ("CW033", _) => tr!("Mỗi cuộc trò chuyện có tối đa 50 tin ghim. Bỏ ghim bớt rồi thử lại."),
                ("CW032", _) => tr!("Bạn đã trả lời câu đố này rồi."),
                ("CW031", _) => tr!("Bạn có tối đa 500 tin đánh dấu sao. Bỏ bớt rồi thử lại."),
                // 42703: a column that a newer migration adds.
                ("PGRST202" | "PGRST205" | "42703", _) => tr!("Máy chủ chưa chạy migration của Wave."),
                ("InvalidMimeType" | "invalid_mime_type", _) => tr!("Loại ảnh này không dùng được. Chọn ảnh JPEG hoặc PNG."),
                ("EntityTooLarge" | "Payload too large", _) | (_, 413) => tr!("File quá lớn."),
                (_, 429) => tr!("Thao tác quá nhanh. Đợi một lát rồi thử lại."),
                (_, 401) => tr!("Phiên đăng nhập đã hết hạn."),
                _ => tr!("Máy chủ từ chối yêu cầu."),
            },
            Self::Unexpected => tr!("Máy chủ trả về dữ liệu lạ."),
            Self::Missing => tr!("File không còn trên máy."),
        }
    }
}

pub(super) async fn get<T: DeserializeOwned>(path: &str, token: &str) -> Result<T, ApiError> {
    decode(&send("GET", path, Some(token), None).await?)
}

/// A GET of what anybody may see.
pub(super) async fn get_open<T: DeserializeOwned>(path: &str) -> Result<T, ApiError> {
    decode(&send("GET", path, None, None).await?)
}

pub(super) async fn post<T: DeserializeOwned>(
    path: &str,
    token: Option<&str>,
    body: &impl Serialize,
) -> Result<T, ApiError> {
    decode(&post_text(path, token, body).await?)
}

/// A PATCH, PUT or DELETE whose answer is not needed.
pub(super) async fn change(
    method: &str,
    path: &str,
    token: &str,
    body: &impl Serialize,
) -> Result<(), ApiError> {
    let body = serde_json::to_vec(body).map_err(|_| ApiError::Unexpected)?;
    send(method, path, Some(token), Some(body)).await.map(drop)
}

/// A POST whose answer is not needed, or is empty.
pub(super) async fn post_text(
    path: &str,
    token: Option<&str>,
    body: &impl Serialize,
) -> Result<String, ApiError> {
    let body = serde_json::to_vec(body).map_err(|_| ApiError::Unexpected)?;
    send("POST", path, token, Some(body)).await
}

async fn send(
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Option<Vec<u8>>,
) -> Result<String, ApiError> {
    let mut request = HttpRequest::new(method, url(path)).header("Accept", "application/json");
    if let Some(body) = body {
        request = request.header("Content-Type", "application/json").body(body);
    }
    let answer = transfer(request, token).await?;
    Ok(String::from_utf8_lossy(&answer).into_owned())
}

pub(super) fn url(path: &str) -> String {
    format!("{}{path}", config::base_url())
}

/// Sends a request of any content; the body of the answer.
pub(super) async fn transfer(
    request: HttpRequest,
    token: Option<&str>,
) -> Result<Vec<u8>, ApiError> {
    let mut request = request.header("apikey", config::SUPABASE_KEY);
    if let Some(token) = token {
        request = request.header("Authorization", format!("Bearer {token}"));
    }
    let method = request.method.clone();
    let response = fetch(request).await.map_err(|error| {
        log::warn!("{method} request failed: {error}");
        ApiError::Network
    })?;
    if response.ok() {
        return Ok(response.body);
    }
    let status = response.status();
    let error: Value = serde_json::from_str(&response.text()).unwrap_or_default();
    // Storage names it `error`, in older versions.
    let code = ["error_code", "code", "error"]
        .iter()
        .find_map(|key| error[*key].as_str())
        .unwrap_or_default()
        .to_owned();
    log::warn!("{method} refused: {status} {code}");
    Err(ApiError::Refused { status, code })
}

fn decode<T: DeserializeOwned>(text: &str) -> Result<T, ApiError> {
    serde_json::from_str(text).map_err(|error| {
        log::error!("unexpected response: {error}");
        ApiError::Unexpected
    })
}
