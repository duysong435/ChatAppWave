//! Two-step verification: a code of an authenticator app after the password or
//! Google. Supabase Auth calls the app a factor. The database refuses a session
//! that owes the code (`check_session`), so asking for it here is not what keeps
//! others out.

use serde::Deserialize;
use serde_json::{Value, json};

use super::{
    auth::{self, Session, TokenResponse},
    http::{self, ApiError},
};

/// How many digits an authenticator app shows, and a recovery code has.
pub(crate) const CODE: usize = 6;
const RECOVERY: usize = 20;

/// An authenticator app that is not in use until its first code.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NewFactor {
    pub(crate) id: String,
    /// For typing it into the app by hand.
    pub(crate) secret: String,
    /// As a link, which opens the app or is scanned by it.
    pub(crate) uri: String,
}

/// A secret for an authenticator app.
pub(crate) async fn add(token: &str) -> Result<NewFactor, ApiError> {
    #[derive(Deserialize)]
    struct Totp {
        secret: String,
        uri: String,
    }
    #[derive(Deserialize)]
    struct Answer {
        id: String,
        totp: Totp,
    }
    // Of tries that were given up. The server takes no two of one name.
    for left in auth::factors(token).await?.iter().filter(|factor| !factor.in_use()) {
        remove(token, &left.id).await?;
    }
    let body = json!({ "factor_type": "totp", "friendly_name": "Wave", "issuer": "Wave" });
    let Answer { id, totp } = http::post("/auth/v1/factors", Some(token), &body).await?;
    Ok(NewFactor { id, secret: totp.secret, uri: totp.uri })
}

/// Gives a code of the authenticator app. The session goes on with other tokens;
/// the server ends the user's sessions that did not give one.
pub(crate) async fn verify(token: &str, factor: &str, code: &str) -> Result<Session, ApiError> {
    let asked: Value = http::post(&format!("/auth/v1/factors/{factor}/challenge"), Some(token), &json!({})).await?;
    let body = json!({ "challenge_id": asked["id"], "code": code });
    let answer: TokenResponse = http::post(&format!("/auth/v1/factors/{factor}/verify"), Some(token), &body).await?;
    Ok(answer.into())
}

pub(crate) async fn remove(token: &str, factor: &str) -> Result<(), ApiError> {
    match http::change("DELETE", &format!("/auth/v1/factors/{factor}"), token, &json!({})).await {
        // Gone already.
        Err(problem) if problem.is("mfa_factor_not_found") => Ok(()),
        other => other,
    }
}

/// Another recovery code, in place of an earlier one. Only right after
/// [`verify`].
pub(crate) async fn new_recovery_code(token: &str) -> Result<String, ApiError> {
    http::post("/rest/v1/rpc/new_recovery_code", Some(token), &json!({})).await
}

/// What the user typed as their code.
#[derive(Clone, Debug, PartialEq)]
enum Typed {
    Code(String),
    Recovery(String),
}

impl Typed {
    /// `None`: neither has so many digits. Spaces and dashes do not count.
    fn parse(text: &str) -> Option<Self> {
        let digits: String = text.chars().filter(char::is_ascii_digit).collect();
        match digits.len() {
            CODE => Some(Self::Code(digits)),
            RECOVERY => Some(Self::Recovery(digits)),
            _ => None,
        }
    }
}

/// Whether `text` is a recovery code, which turns two-step verification off.
pub(crate) fn is_recovery(text: &str) -> bool {
    matches!(Typed::parse(text), Some(Typed::Recovery(_)))
}

/// The second step for `session`, with either code.
pub(crate) async fn pass(session: Session, factor: &str, text: &str) -> Result<Session, ApiError> {
    let refused = |code: &str| Err(ApiError::Refused { status: 400, code: code.to_owned() });
    match Typed::parse(text) {
        None => refused("no_code"),
        Some(Typed::Code(code)) => verify(&session.access_token, factor, &code).await,
        Some(Typed::Recovery(code)) => {
            let body = json!({ "p_code": code });
            let right = http::post("/rest/v1/rpc/use_recovery_code", Some(&session.access_token), &body).await?;
            if right { Ok(session) } else { refused("wrong_recovery") }
        }
    }
}

/// `code` in groups of `size`, to be read and copied by hand.
pub(crate) fn in_groups(code: &str, size: usize) -> String {
    let letters: Vec<char> = code.chars().collect();
    letters.chunks(size).map(|group| group.iter().collect::<String>()).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn either_code_is_known_by_its_length() {
        assert_eq!(Typed::parse("123 456"), Some(Typed::Code("123456".to_owned())));
        assert_eq!(Typed::parse("1234 5678-9012 3456 7890"), Some(Typed::Recovery("12345678901234567890".to_owned())));
        assert_eq!((Typed::parse("12345"), Typed::parse(""), Typed::parse("abcdef")), (None, None, None));
    }

    #[test]
    fn a_long_code_is_shown_in_groups() {
        assert_eq!(in_groups("ABCDEFGHIJ", 4), "ABCD EFGH IJ");
        assert!(is_recovery(&in_groups("12345678901234567890", 4)));
    }
}
