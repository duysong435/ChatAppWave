//! The camera of a round video: a page in a web view, as for calls. It hands the
//! video over in parts while it records.

use std::rc::Rc;

use base64::{Engine, prelude::BASE64_STANDARD};
use nsh_core::prelude::*;
use serde::Deserialize;

/// How wide the circle is, with its ring.
const WIDTH: f32 = 300.0;

/// What the page says.
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub(super) enum Said {
    /// The camera shows.
    Ready,
    Started { mime: String },
    /// More of the file, in base64.
    Part { data: String },
    /// That was all of it.
    Done,
    /// By the name the web has for it.
    Error { name: String },
}

/// What the page is asked for.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Ask {
    Start,
    Stop,
    Flip,
}

pub(super) fn bytes(data: &str) -> Option<Vec<u8>> {
    BASE64_STANDARD.decode(data).ok()
}

#[cfg(not(test))]
pub(super) fn picture(page: ElementRef, hear: Rc<dyn Fn(Said)>) -> impl IntoElement {
    web_view_html(include_str!("page.html"), Some(crate::call::ORIGIN))
        .element_ref(&page)
        .w(px(WIDTH))
        .h(px(WIDTH))
        .on_message(move |text: &str| match serde_json::from_str(text) {
            Ok(said) => hear(said),
            Err(_) => log::warn!("round: the page said something odd"),
        })
}

#[cfg(not(test))]
pub(super) fn ask(page: ElementRef, _: &Rc<dyn Fn(Said)>, what: Ask) {
    page.post_message(match what {
        Ask::Start => "start",
        Ask::Stop => "stop",
        Ask::Flip => "flip",
    });
}

/// No web view in the tests: the camera is there at once, unless the file
/// `camera-answer` says "no", and its video is a few bytes.
#[cfg(test)]
pub(super) fn picture(_: ElementRef, hear: Rc<dyn Fn(Said)>) -> impl IntoElement {
    spawn(async move {
        timer(std::time::Duration::from_millis(50)).await;
        let said = data_dir().and_then(|dir| std::fs::read_to_string(dir.join("camera-answer")).ok());
        hear(if said.as_deref() == Some("no") {
            Said::Error { name: "NotAllowedError".to_owned() }
        } else {
            Said::Ready
        });
    });
    view().size(px(WIDTH))
}

#[cfg(test)]
pub(super) fn ask(_: ElementRef, hear: &Rc<dyn Fn(Said)>, what: Ask) {
    match what {
        Ask::Start => {
            hear(Said::Started { mime: "video/webm".to_owned() });
            hear(Said::Part { data: "cm91bmQg".to_owned() });
        }
        Ask::Stop => {
            hear(Said::Part { data: "dmlkZW8=".to_owned() });
            hear(Said::Done);
        }
        Ask::Flip => {}
    }
}
