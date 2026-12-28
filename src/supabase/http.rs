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
}

impl ApiError {
    /// Whether trying the same request again later can succeed.
    pub(crate) fn is_temporary(&self) -> bool {
        match self {
            Self::Network => true,
            Self::Refused { status, .. } => *status >= 500 || matches!(status, 408 | 429),
            Self::Unexpected => false,
        }
    }

    /// What to tell the user.
    pub(crate) fn message(&self) -> &'static str {
        match self {
            Self::Network => "Không có kết nối mạng. Thử lại sau.",
            Self::Refused { status, code } => match (code.as_str(), *status) {
                ("invalid_credentials", _) => "Email hoặc mật khẩu không đúng.",
                ("email_not_confirmed", _) => "Email chưa được xác nhận. Kiểm tra hộp thư.",
                ("user_already_exists" | "email_exists", _) => "Email này đã có tài khoản.",
                ("wrong_password", _) => "Mật khẩu hiện tại không đúng.",
                ("same_password", _) => "Mật khẩu mới phải khác mật khẩu cũ.",
                ("CW007", _) => "Nhập lại mật khẩu rồi thử lại.",
                ("weak_password", _) => "Mật khẩu quá yếu.",
                ("email_address_invalid" | "validation_failed", _) => "Email không hợp lệ.",
                ("signup_disabled", _) => "Máy chủ đang tắt đăng ký.",
                // The profile trigger failed: the username is taken.
                ("unexpected_failure", 500) => "Tên người dùng đã có người dùng.",
                ("CW001", _) => "Hai bạn cần kết bạn trước.",
                ("CW002", _) => "Không thể kết bạn với người này.",
                ("CW003", _) => "Chỉ trưởng nhóm làm được việc này.",
                ("CW004", _) => "Nhóm đã đủ 200 người.",
                ("CW005", _) => "Không tìm thấy, hoặc bạn không còn quyền.",
                ("CW006", _) => "Bạn có quá nhiều lời mời đang chờ.",
                ("PGRST202" | "PGRST205", _) => "Máy chủ chưa chạy migration của ChatWave.",
                (_, 429) => "Thao tác quá nhanh. Đợi một lát rồi thử lại.",
                (_, 401) => "Phiên đăng nhập đã hết hạn.",
                _ => "Máy chủ từ chối yêu cầu.",
            },
            Self::Unexpected => "Máy chủ trả về dữ liệu lạ.",
        }
    }
}

pub(super) async fn get<T: DeserializeOwned>(path: &str, token: &str) -> Result<T, ApiError> {
    decode(&send("GET", path, Some(token), None).await?)
}

pub(super) async fn post<T: DeserializeOwned>(
    path: &str,
    token: Option<&str>,
    body: &impl Serialize,
) -> Result<T, ApiError> {
    decode(&post_text(path, token, body).await?)
}

/// A PATCH or PUT whose answer is not needed.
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
    let mut request = HttpRequest::new(method, format!("{}{path}", config::base_url()))
        .header("apikey", config::SUPABASE_KEY)
        .header("Accept", "application/json");
    if let Some(token) = token {
        request = request.header("Authorization", format!("Bearer {token}"));
    }
    if let Some(body) = body {
        request = request.header("Content-Type", "application/json").body(body);
    }
    let response = fetch(request).await.map_err(|error| {
        log::warn!("{method} request failed: {error}");
        ApiError::Network
    })?;
    if response.ok() {
        return Ok(response.text());
    }
    let status = response.status();
    let error: Value = serde_json::from_str(&response.text()).unwrap_or_default();
    let code = ["error_code", "code"]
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
