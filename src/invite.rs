//! Links to groups and people: what they look like, and opening the app by one.

use std::fmt::Write;

use nsh_core::prelude::*;
use qrcodegen::{QrCode, QrCodeEcc};

use crate::{
    config, google,
    nav::{self, Route},
    snaps,
};

const IN_APP: &str = "chatwave://join/";
/// The function that leads from a browser on to the app.
const ON_SERVER: &str = "/functions/v1/join?c=";
/// What Wave's widget opens, with "/" and the id of what it shows.
const SNAPS_IN_APP: &str = "chatwave://snaps";
const PERSON_IN_APP: &str = "chatwave://user/";
const PERSON_ON_SERVER: &str = "/functions/v1/join?u=";
/// 16 bytes in base64url.
const CODE_LENGTH: usize = 22;
/// The light edge a scanner needs around a code, in its squares.
const EDGE: i32 = 4;

/// The link to send: any app shows it as one, and any browser opens it.
pub(crate) fn link(code: &str) -> String {
    format!("{}{ON_SERVER}{code}", config::base_url())
}

/// The code in a link to a group.
pub(crate) fn code_of(link: &str) -> Option<&str> {
    let code = link
        .strip_prefix(IN_APP)
        .or_else(|| link.strip_prefix(config::base_url())?.strip_prefix(ON_SERVER))?
        .trim_end_matches('/');
    let fits = |c: u8| c.is_ascii_alphanumeric() || c == b'-' || c == b'_';
    (code.len() == CODE_LENGTH && code.bytes().all(fits)).then_some(code)
}

/// The link to a person, by their username.
pub(crate) fn link_to_person(username: &str) -> String {
    format!("{}{PERSON_ON_SERVER}{username}", config::base_url())
}

/// The username in a link to a person.
pub(crate) fn person_of(link: &str) -> Option<&str> {
    let name = link
        .strip_prefix(PERSON_IN_APP)
        .or_else(|| link.strip_prefix(config::base_url())?.strip_prefix(PERSON_ON_SERVER))?
        .trim_end_matches('/');
    let fits = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_';
    ((3..=20).contains(&name.len()) && name.bytes().all(fits)).then_some(name)
}

/// Whether it was a link to a group, a person or the snaps, whose page opens then.
pub(crate) fn open(link: &str) -> bool {
    let route = code_of(link)
        .map(|code| Route::Join(code.to_owned()))
        .or_else(|| person_of(link).map(|name| Route::Person(name.to_owned())))
        .or_else(|| {
            let id = link.strip_prefix(SNAPS_IN_APP)?.trim_start_matches('/');
            snaps::ask_for(id);
            Some(Route::Snaps)
        });
    let leads = route.is_some();
    if let Some(route) = route {
        dismiss_keyboard();
        // The snaps may be open under other pages.
        nav::show(route);
    }
    leads
}

/// Opens what links from outside lead to, as long as the app runs. The page of
/// one that comes while nobody is signed in shows once somebody is.
pub(crate) fn run() {
    spawn(async {
        loop {
            let link = next_url_scheme_open().await;
            if !google::came_back(&link) && !open(&link) {
                log::warn!("a link leads nowhere");
            }
        }
    });
}

/// `text` as a QR code: an SVG in the color of what shows it.
pub(crate) fn qr(text: &str) -> Option<String> {
    let code = QrCode::encode_text(text, QrCodeEcc::Medium).ok()?;
    let side = code.size() + 2 * EDGE;
    let mut path = String::new();
    for y in 0..code.size() {
        let mut x = 0;
        while x < code.size() {
            let start = x;
            while x < code.size() && code.get_module(x, y) {
                x += 1;
            }
            if x > start {
                let _ = write!(path, "M{} {}h{}v1h-{}z", start + EDGE, y + EDGE, x - start, x - start);
            }
            x += 1;
        }
    }
    Some(format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {side} {side}" fill="currentColor" shape-rendering="crispEdges"><path d="{path}"/></svg>"#
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE: &str = "abcdefghijklmnopqrst-_";

    #[test]
    fn only_links_to_groups_have_a_code() {
        assert_eq!(code_of(&link(CODE)), Some(CODE));
        assert_eq!(code_of(&format!("chatwave://join/{CODE}")), Some(CODE));
        for other in [
            "https://a.vn".to_owned(),
            "chatwave://join/short".to_owned(),
            format!("https://evil.vn/functions/v1/join?c={CODE}"),
            format!("chatwave://join/{}", CODE.replace('a', "/")),
            format!("{}&x=1", link(CODE)),
        ] {
            assert_eq!(code_of(&other), None, "{other}");
        }
    }

    #[test]
    fn only_links_to_people_have_a_name() {
        assert_eq!(person_of(&link_to_person("lan_99")), Some("lan_99"));
        assert_eq!(person_of("chatwave://user/lan_99"), Some("lan_99"));
        for other in ["chatwave://user/la", "chatwave://user/Lan", "chatwave://user/lan&select=x", "https://a.vn"] {
            assert_eq!(person_of(other), None, "{other}");
        }
        assert_eq!(person_of(&link(CODE)), None);
    }

    #[test]
    fn a_link_fits_in_a_code() {
        let drawing = qr(&link(CODE)).unwrap();
        // The corner every code has: seven squares in a row.
        assert!(drawing.contains("M4 4h7v1h-7z"), "{drawing}");
    }
}
