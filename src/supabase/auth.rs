//! Accounts: sign-up, sign-in and the session's tokens.

use nsh_core::time::unix_ms;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::http::{self, ApiError};
use crate::{google, phone};

/// What an account is known by to the server.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Login {
    Email(String),
    /// As [`phone::normalize`] has it.
    Phone(String),
}

impl Login {
    /// `None`: neither an address nor a number.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if text.contains('@') {
            return Some(Self::Email(text.to_owned()));
        }
        phone::normalize(text).map(Self::Phone)
    }

    /// `body` with the address or the number.
    fn with(&self, mut body: Value) -> Value {
        match self {
            Self::Email(email) => body["email"] = json!(email),
            Self::Phone(phone) => body["phone"] = json!(phone),
        }
        body
    }
}

impl std::fmt::Display for Login {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (Self::Email(text) | Self::Phone(text)) = self;
        f.write_str(text)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Session {
    pub(crate) access_token: String,
    pub(crate) refresh_token: String,
    /// By this device's clock, so a wrong clock does not matter.
    pub(crate) expires_at_ms: f64,
    pub(crate) user_id: String,
}

/// A session just begun. With two-step verification on, the server lets it do
/// nothing until the user gave their code.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Entry {
    pub(crate) session: Session,
    /// The authenticator app the code is to come from; `None`: nothing is owed.
    pub(crate) factor: Option<String>,
}

/// What an account signs in with.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Account {
    pub(crate) login: Login,
    /// The authenticator app, with two-step verification on.
    pub(crate) factor: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct TokenResponse {
    access_token: String,
    refresh_token: String,
    expires_in: f64,
    user: User,
}

#[derive(Deserialize)]
struct User {
    id: String,
    #[serde(default)]
    factors: Vec<Factor>,
}

/// An authenticator app, as the server has it.
#[derive(Deserialize)]
pub(super) struct Factor {
    pub(super) id: String,
    status: String,
}

impl Factor {
    /// Whether it ever gave a code: before that it counts for nothing.
    pub(super) fn in_use(&self) -> bool {
        self.status == "verified"
    }
}

fn in_use(factors: Vec<Factor>) -> Option<String> {
    factors.into_iter().find(Factor::in_use).map(|factor| factor.id)
}

impl From<TokenResponse> for Entry {
    fn from(mut response: TokenResponse) -> Self {
        let factor = in_use(std::mem::take(&mut response.user.factors));
        Self { session: response.into(), factor }
    }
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

/// Makes an account. The server makes its username of `display_name`. `None`:
/// the user must confirm the address or the number first.
pub(crate) async fn sign_up(
    login: &Login,
    password: &str,
    display_name: &str,
    policy: &str,
) -> Result<Option<Session>, ApiError> {
    let data = json!({ "display_name": display_name, "agreed_policy": policy });
    let body = login.with(json!({ "password": password, "data": data }));
    let response: Value = http::post("/auth/v1/signup", None, &body).await?;
    if response.get("access_token").is_none() {
        return Ok(None);
    }
    serde_json::from_value::<TokenResponse>(response)
        .map(|response| Some(response.into()))
        .map_err(|_| ApiError::Unexpected)
}

pub(crate) async fn sign_in(login: &Login, password: &str) -> Result<Entry, ApiError> {
    let body = login.with(json!({ "password": password }));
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

/// Whether the server lets people in with Google.
pub(crate) async fn has_google() -> Result<bool, ApiError> {
    let settings: Value = http::get_open("/auth/v1/settings").await?;
    Ok(settings["external"]["google"].as_bool().unwrap_or(false))
}

/// The address of Google's page, which leads to `back` with a code. `challenge`:
/// the hash of what [`exchange`] gives. `email`: the account expected, else the
/// user chooses one.
pub(crate) fn google_page(back: &str, challenge: &str, email: Option<&str>) -> String {
    let who = email.map_or_else(
        || "prompt=select_account".to_owned(),
        |email| format!("login_hint={}", google::in_address(email)),
    );
    http::url(&format!(
        "/auth/v1/authorize?provider=google&redirect_to={}&code_challenge={challenge}&code_challenge_method=s256&{who}",
        google::in_address(back)
    ))
}

/// The session for the code Google's page led back with, which works once.
pub(crate) async fn exchange(code: &str, secret: &str) -> Result<Entry, ApiError> {
    let body = json!({ "auth_code": code, "code_verifier": secret });
    let response: TokenResponse = http::post("/auth/v1/token?grant_type=pkce", None, &body).await?;
    Ok(response.into())
}

/// Whether the account was there before Google, and nobody said yet whose it is.
pub(crate) async fn google_waits(token: &str) -> Result<bool, ApiError> {
    http::post("/rest/v1/rpc/google_waits", Some(token), &json!({})).await
}

/// Says whose it is, with its password: `false` if that is wrong. `None` drops
/// the password, and signs the others out.
pub(crate) async fn settle_google(token: &str, password: Option<&str>) -> Result<bool, ApiError> {
    http::post("/rest/v1/rpc/settle_google", Some(token), &json!({ "p_password": password })).await
}

/// Whether the account has a password: one made with Google has none until the
/// user sets it.
pub(crate) async fn has_password(token: &str) -> Result<bool, ApiError> {
    http::post("/rest/v1/rpc/has_password", Some(token), &json!({})).await
}

/// The user's authenticator apps, also those that are not in use.
pub(super) async fn factors(token: &str) -> Result<Vec<Factor>, ApiError> {
    Ok(http::get::<User>("/auth/v1/user", token).await?.factors)
}

/// What the user signs in with.
pub(crate) async fn account(token: &str) -> Result<Account, ApiError> {
    let mut user: Value = http::get("/auth/v1/user", token).await?;
    let factors = match user["factors"].take() {
        Value::Null => Vec::new(),
        factors => serde_json::from_value(factors).map_err(|_| ApiError::Unexpected)?,
    };
    Ok(Account { login: login(&user)?, factor: in_use(factors) })
}

fn login(user: &Value) -> Result<Login, ApiError> {
    // The one that is not used is empty.
    let given = |key: &str| user[key].as_str().filter(|text| !text.is_empty());
    match (given("email"), given("phone")) {
        (Some(email), _) => Ok(Login::Email(email.to_owned())),
        // The server leaves the + out.
        (None, Some(phone)) => Ok(Login::Phone(format!("+{}", phone.trim_start_matches('+')))),
        (None, None) => Err(ApiError::Unexpected),
    }
}

/// Changes the password. The server ends the user's other sessions.
pub(crate) async fn change_password(token: &str, password: &str) -> Result<(), ApiError> {
    http::change("PUT", "/auth/v1/user", token, &json!({ "password": password })).await
}

/// Keeps with the account which privacy policy its user agreed to, as
/// [`sign_up`] does.
pub(crate) async fn agree(token: &str, policy: &str) -> Result<(), ApiError> {
    http::change("PUT", "/auth/v1/user", token, &json!({ "data": { "agreed_policy": policy } })).await
}

/// Sends a code to reset the password. Whether the address or the number has
/// an account is not told.
pub(crate) async fn recover(login: &Login) -> Result<(), ApiError> {
    let sent = match login {
        Login::Email(_) => http::post_text("/auth/v1/recover", None, &login.with(json!({}))).await,
        // There is no recovery by SMS: the code of a sign-in does the same.
        Login::Phone(_) => {
            http::post_text("/auth/v1/otp", None, &login.with(json!({ "create_user": false }))).await
        }
    };
    match sent {
        // What the server says of a number without an account.
        Err(problem) if problem.is("otp_disabled") || problem.is("user_not_found") => Ok(()),
        other => other.map(drop),
    }
}

/// Signs in with the code of [`recover`], which works once.
pub(crate) async fn verify_recovery(login: &Login, code: &str) -> Result<Entry, ApiError> {
    if let Login::Phone(phone) = login {
        return verify_phone(phone, code).await;
    }
    let body = login.with(json!({ "type": "recovery", "token": code }));
    let response: TokenResponse = http::post("/auth/v1/verify", None, &body).await?;
    Ok(response.into())
}

/// Signs in with a code sent by SMS, which works once, and confirms the number.
pub(crate) async fn verify_phone(phone: &str, code: &str) -> Result<Entry, ApiError> {
    let body = json!({ "type": "sms", "phone": phone, "token": code });
    let response: TokenResponse = http::post("/auth/v1/verify", None, &body).await?;
    Ok(response.into())
}

/// Sends another code to a number that is not confirmed yet.
pub(crate) async fn resend_code(phone: &str) -> Result<(), ApiError> {
    http::post_text("/auth/v1/resend", None, &json!({ "type": "sms", "phone": phone })).await.map(drop)
}

/// The shown name of an account whose number was confirmed just now. The server
/// makes a username of it.
pub(crate) async fn name_sign_up(token: &str, display_name: &str) -> Result<(), ApiError> {
    let body = json!({ "p_username": null, "p_display_name": display_name });
    http::post_text("/rest/v1/rpc/finish_sign_up", Some(token), &body).await.map(drop)
}

/// The names of an account that came from Google.
pub(crate) async fn finish_sign_up(token: &str, username: &str, display_name: &str) -> Result<(), ApiError> {
    let body = json!({ "p_username": username, "p_display_name": display_name });
    http::post_text("/rest/v1/rpc/finish_sign_up", Some(token), &body).await.map(drop)
}

/// Revokes this device's session on the server.
pub(crate) async fn sign_out(token: &str) -> Result<(), ApiError> {
    http::post_text("/auth/v1/logout?scope=local", Some(token), &json!({}))
        .await
        .map(drop)
}
