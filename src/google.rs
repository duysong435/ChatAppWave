//! Signing in with Google, on Google's own page in the browser. The app goes
//! there with the hash of a secret and comes back by a link with a code, which
//! is worth nothing without the secret (PKCE): another app that claims the link
//! gets no session, and neither does a link somebody made up.

use std::{fmt::Write, rc::Rc};

use nsh_core::{prelude::*, storage::Storage};
use ring::digest::{SHA256, digest};

use crate::{
    supabase::{
        ApiError,
        auth::{self, Session},
    },
    ui,
};

#[cfg(target_os = "android")]
#[path = "google/android.rs"]
mod platform;
#[cfg(not(target_os = "android"))]
#[path = "google/none.rs"]
mod platform;

/// Where the secret is kept: the system may end the app while the browser is
/// in front.
const KEY: &str = "google";
/// The link back. `supabase/setup-google.mjs` tells the server to allow it.
const BACK: &str = "chatwave://auth";

/// What the browser came back with: a code, or what went wrong.
#[derive(Clone, Debug, PartialEq)]
struct Answer(Result<String, String>);

#[derive(Clone, Default)]
struct Last(Option<Answer>);

/// Opens Google's page. `email`: the account expected, else the user chooses.
pub(crate) async fn ask(email: Option<&str>) -> Result<(), ApiError> {
    let secret = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
    forget();
    let page = auth::google_page(BACK, &base64url(digest(&SHA256, secret.as_bytes()).as_ref()), email);
    if Storage::set_item(KEY, secret).is_err() {
        log::error!("the secret for Google could not be saved");
        return Err(ApiError::Unexpected);
    }
    if platform::open(&page).await || open_url(page).await {
        Ok(())
    } else {
        Err(refused("no_browser"))
    }
}

/// Whether `link` is the way back from Google; the page that asked for it hears
/// of it by [`when_back`].
pub(crate) fn came_back(link: &str) -> bool {
    let Some(rest) = link.strip_prefix(BACK).filter(|rest| rest.is_empty() || rest.starts_with(['?', '#', '/']))
    else {
        return false;
    };
    if Storage::get_item(KEY).is_none() {
        log::warn!("nobody asked Google");
        return true;
    }
    // Errors come after a #, too.
    let value = |name: &str| {
        rest.split(['?', '#', '&']).find_map(|part| part.split_once('=').filter(|(key, _)| *key == name)).map(|(_, v)| v)
    };
    let answer = match (value("code"), value("error_code").or_else(|| value("error"))) {
        (Some(code), _) if !code.is_empty() => Ok(code.to_owned()),
        (_, problem) => Err(match value("error") {
            // The user went back.
            Some("access_denied") if value("error_code").is_none_or(|code| code == "access_denied") => "google_denied",
            _ => problem.unwrap_or("google_failed"),
        }
        .to_owned()),
    };
    global::<Last>().set(Last(Some(Answer(answer))));
    true
}

/// Does `then` with the session each time the user comes back to this page from
/// Google.
pub(crate) fn when_back<F>(busy: Signal<bool>, error: Signal<Option<&'static str>>, then: impl Fn(Session) -> F + 'static)
where
    F: Future<Output = Result<(), ApiError>> + 'static,
{
    let then = Rc::new(then);
    // Not the effect's own: using the answer up runs the effect again, which
    // would end the work it began.
    let page = Owner::current();
    effect(move || {
        if busy.get() {
            return;
        }
        if let Some(answer) = global::<Last>().with(|last| last.0.clone()) {
            let then = then.clone();
            page.run(|| ui::attempt(busy, error, async move { then(session(answer).await?).await }));
        }
    });
}

/// The session an answer is good for, once.
async fn session(answer: Answer) -> Result<Session, ApiError> {
    let secret = Storage::get_item(KEY);
    forget();
    let code = answer.0.map_err(|problem| refused(&problem))?;
    auth::exchange(&code, &secret.unwrap_or_default()).await
}

/// Nobody waits for an answer any more.
pub(crate) fn forget() {
    Storage::remove_item(KEY);
    global::<Last>().set(Last(None));
}

fn refused(code: &str) -> ApiError {
    ApiError::Refused { status: 400, code: code.to_owned() }
}

/// A username made of a name, for the user to change: "Nguyễn Văn A" is
/// "nguyenvana". Empty when too little is left.
pub(crate) fn username_of(name: &str) -> String {
    let plain: String = name
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'à' | 'á' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ằ' | 'ắ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ầ' | 'ấ' | 'ẩ' | 'ẫ' | 'ậ' => 'a',
            'è' | 'é' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ề' | 'ế' | 'ể' | 'ễ' | 'ệ' => 'e',
            'ì' | 'í' | 'ỉ' | 'ĩ' | 'ị' => 'i',
            'ò' | 'ó' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ồ' | 'ố' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ờ' | 'ớ' | 'ở' | 'ỡ' | 'ợ' => 'o',
            'ù' | 'ú' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ừ' | 'ứ' | 'ử' | 'ữ' | 'ự' => 'u',
            'ỳ' | 'ý' | 'ỷ' | 'ỹ' | 'ỵ' => 'y',
            'đ' => 'd',
            other => other,
        })
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        .take(20)
        .collect();
    if plain.len() < 3 { String::new() } else { plain }
}

/// Whether the server made this username up, for somebody who chose none yet.
pub(crate) fn is_made_up(username: &str) -> bool {
    username
        .strip_prefix("user_")
        .is_some_and(|rest| rest.len() == 12 && rest.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}

/// `text` as a value in an address.
pub(crate) fn in_address(text: &str) -> String {
    text.bytes().fold(String::new(), |mut out, byte| {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
        out
    })
}

/// Without the padding, as PKCE has it.
fn base64url(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let bits = chunk.iter().enumerate().fold(0_u32, |bits, (i, byte)| bits | u32::from(*byte) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            out.push(char::from(LETTERS[(bits >> (18 - 6 * i) & 63) as usize]));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hash_is_as_the_standard_has_it() {
        // The example of RFC 7636, appendix B.
        let secret = b"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(base64url(digest(&SHA256, secret).as_ref()), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        assert_eq!((base64url(b"f"), base64url(b"fo")), ("Zg".to_owned(), "Zm8".to_owned()));
    }

    #[test]
    fn a_name_becomes_a_username() {
        assert_eq!(username_of("Nguyễn Thị Đỗ Quyên"), "nguyenthidoquyen");
        assert_eq!(username_of("ĐẶNG Vỹ 99"), "dangvy99");
        assert_eq!(username_of("Lý"), "");
        assert_eq!(username_of("Аня 😀"), "");
        assert_eq!(username_of(&"abc".repeat(9)).len(), 20);
    }

    #[test]
    fn a_made_up_username_is_known() {
        assert!(is_made_up("user_0123456789ab"));
        assert!(!is_made_up("user_lan") && !is_made_up("user_0123456789aZ") && !is_made_up("lan"));
    }
}
