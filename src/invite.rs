//! Links to groups: what they look like, and opening the app by one.

use std::fmt::Write;

use nsh_core::prelude::*;
use qrcodegen::{QrCode, QrCodeEcc};

use crate::{
    config,
    nav::{self, Route},
};

const IN_APP: &str = "chatwave://join/";
/// The function that leads from a browser on to the app.
const ON_SERVER: &str = "/functions/v1/join?c=";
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

/// Whether it was a link to a group, whose page opens then.
pub(crate) fn open(link: &str) -> bool {
    let code = code_of(link);
    if let Some(code) = code {
        dismiss_keyboard();
        nav::push(Route::Join(code.to_owned()));
    }
    code.is_some()
}

/// Opens what links from outside lead to, while its owner lives; one from
/// before waits for it.
pub(crate) fn run() {
    spawn(async {
        loop {
            let link = next_url_scheme_open().await;
            if !open(&link) {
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
    fn a_link_fits_in_a_code() {
        let drawing = qr(&link(CODE)).unwrap();
        // The corner every code has: seven squares in a row.
        assert!(drawing.contains("M4 4h7v1h-7z"), "{drawing}");
    }
}
