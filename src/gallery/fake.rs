//! Pictures for the tests: `a01.jpg` to `a11.jpg` and a video of 12 seconds. The
//! user lets the app see them, unless the file `gallery-answer` says "no" or "some";
//! "kept": they let it see some in an earlier run, and refuse if asked again.
//! No small picture can be made while there is a file `gallery-broken`. With a file
//! `gallery-real` a copy is a picture of 80 × 40 pixels, else it is only the name.

use std::{fs, path::Path};

use nsh_core::prelude::*;

use super::{Access, Copied, Item};

pub(super) const AVAILABLE: bool = true;

fn said() -> Option<String> {
    data_dir().and_then(|dir| fs::read_to_string(dir.join("gallery-answer")).ok())
}

pub(super) async fn ask() -> Access {
    match said().as_deref() {
        Some("no" | "kept") => Access::Refused,
        Some("some") => Access::Picked,
        _ => Access::All,
    }
}

pub(super) fn allowed(before: Access) -> Access {
    if said().as_deref() == Some("kept") { Access::Picked } else { before }
}

pub(super) fn list() -> Option<Vec<Item>> {
    let clip = Item { id: 100, seconds: Some(12.0), size: 9, mime: "video/mp4".to_owned(), name: "bien.mp4".to_owned() };
    let picture = |id: i64| Item {
        id,
        seconds: None,
        size: 9,
        mime: "image/jpeg".to_owned(),
        name: format!("a{id:02}.jpg"),
    };
    Some(std::iter::once(clip).chain((1..12).map(picture)).collect())
}

pub(super) fn small(_: &Item, to: &Path) -> bool {
    let broken = to.ancestors().nth(2).is_some_and(|dir| dir.join("gallery-broken").exists());
    !broken && fs::write(to, nsh_core::image::rgba_png(1, 1, &[200; 4])).is_ok()
}

pub(super) fn copy(item: &Item, to: &Path) -> Option<Copied> {
    let real = to.ancestors().nth(2).is_some_and(|dir| dir.join("gallery-real").exists());
    if real {
        fs::write(to, nsh_core::image::rgba_png(80, 40, &[200; 80 * 40 * 4])).ok()?;
        return Some(Copied { mime: "image/png".to_owned(), sides: Some((80.0, 40.0)) });
    }
    fs::write(to, item.name.as_bytes()).ok()?;
    Some(Copied { mime: item.mime.clone(), sides: (!item.is_video()).then_some((4.0, 3.0)) })
}
