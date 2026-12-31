//! The camera of a snap: a page in a web view, as for round videos.

use std::rc::Rc;

use base64::{Engine, prelude::BASE64_STANDARD};
use nsh_core::prelude::*;
use serde::Deserialize;

/// What the page says.
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub(super) enum Said {
    /// The camera shows.
    Ready,
    /// A JPEG in base64, as wide as high: `side` pixels.
    Picture { data: String, side: u32 },
    /// By the name the web has for it.
    Error { name: String },
}

/// What the page is asked for.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Ask {
    Take,
    Flip,
}

pub(super) fn bytes(data: &str) -> Option<Vec<u8>> {
    BASE64_STANDARD.decode(data).ok()
}

#[cfg(not(test))]
pub(super) fn view_of(page: ElementRef, hear: Rc<dyn Fn(Said)>) -> impl IntoElement {
    web_view_html(include_str!("page.html"), Some(crate::call::ORIGIN))
        .element_ref(&page)
        .w_full()
        .h_full()
        .on_message(move |text: &str| match serde_json::from_str(text) {
            Ok(said) => hear(said),
            Err(_) => log::warn!("snaps: the page said something odd"),
        })
}

#[cfg(not(test))]
pub(super) fn ask(page: ElementRef, _: &Rc<dyn Fn(Said)>, what: Ask) {
    page.post_message(match what {
        Ask::Take => "take",
        Ask::Flip => "flip",
    });
}

/// No web view in the tests: the camera is there at once, unless the file
/// `camera-answer` says "no".
#[cfg(test)]
pub(super) fn view_of(_: ElementRef, hear: Rc<dyn Fn(Said)>) -> impl IntoElement {
    spawn(async move {
        timer(std::time::Duration::from_millis(50)).await;
        let said = data_dir().and_then(|dir| std::fs::read_to_string(dir.join("camera-answer")).ok());
        hear(if said.as_deref() == Some("no") {
            Said::Error { name: "NotAllowedError".to_owned() }
        } else {
            Said::Ready
        });
    });
    view()
}

#[cfg(test)]
pub(super) fn ask(_: ElementRef, hear: &Rc<dyn Fn(Said)>, what: Ask) {
    if what == Ask::Take {
        let picture = nsh_core::image::rgba_png(4, 4, &[200; 64]);
        hear(Said::Picture { data: BASE64_STANDARD.encode(picture), side: 4 });
    }
}
