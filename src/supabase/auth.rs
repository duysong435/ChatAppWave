//! Accounts: sign-up, sign-in and the session's tokens.

use nsh_core::time::unix_ms;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::http::{self, ApiError};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Session {
    pub(crate) access_token: String,
    pub(crate) refresh_token: String,
    /// By this device's clock, so a wrong clock does not matter.
    pub(crate) expires_at_ms: f64,
    pub(crate) user_id: String,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: String,
    expires_in: f64,
    user: User,
}

#[derive(Deserialize)]
struct User {
    id: String,
}

impl From<TokenResponse> for Session {
    fn from(response: TokenResponse) -> Self {
        Self {
            access_token: response.access_token,
            refresh_token: response.refresh_token,
            expires_at_ms: unix_ms() + response.expires_in * 1000.0,
            user_id: response.user.id,
        }
    }
}

/// Makes an account: `username` is unique, `display_name` any name. `None`: the user must confirm the e-mail first.
pub(crate) async fn sign_up(
    email: &str,
    password: &str,
    username: &str,
    display_name: &str,
) -> Result<Option<Session>, ApiError> {
    let data = json!({ "username": username, "display_name": display_name });
    let body = json!({ "email": email, "password": password, "data": data });
    let response: Value = http::post("/auth/v1/signup", None, &body).await?;
    if response.get("access_token").is_none() {
        return Ok(None);
    }
    serde_json::from_value::<TokenResponse>(response)
        .map(|response| Some(response.into()))
        .map_err(|_| ApiError::Unexpected)
}

pub(crate) async fn sign_in(email: &str, password: &str) -> Result<Session, ApiError> {
    let body = json!({ "email": email, "password": password });
    let response: TokenResponse =
        http::post("/auth/v1/token?grant_type=password", None, &body).await?;
    Ok(response.into())
}

pub(crate) async fn refresh(refresh_token: &str) -> Result<Session, ApiError> {
    let body = json!({ "refresh_token": refresh_token });
    let response: TokenResponse =
        http::post("/auth/v1/token?grant_type=refresh_token", None, &body).await?;
    Ok(response.into())
}

pub(crate) async fn email(token: &str) -> Result<String, ApiError> {
    let user: Value = http::get("/auth/v1/user", token).await?;
    user["email"].as_str().map(str::to_owned).ok_or(ApiError::Unexpected)
}

/// Changes the password. The server ends the user's other sessions.
pub(crate) async fn change_password(token: &str, password: &str) -> Result<(), ApiError> {
    http::change("PUT", "/auth/v1/user", token, &json!({ "password": password })).await
}

/// Sends a code to reset the password. Whether the address has an account is
/// not told.
pub(crate) async fn recover(email: &str) -> Result<(), ApiError> {
    http::post_text("/auth/v1/recover", None, &json!({ "email": email })).await.map(drop)
}

/// Signs in with the code of [`recover`], which works once.
pub(crate) async fn verify_recovery(email: &str, code: &str) -> Result<Session, ApiError> {
    let body = json!({ "type": "recovery", "email": email, "token": code });
    let response: TokenResponse = http::post("/auth/v1/verify", None, &body).await?;
    Ok(response.into())
}

/// Revokes this device's session on the server.
pub(crate) async fn sign_out(token: &str) -> Result<(), ApiError> {
    http::post_text("/auth/v1/logout?scope=local", Some(token), &json!({}))
        .await
        .map(drop)
}
