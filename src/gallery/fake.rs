//! Pictures for the tests: `a01.jpg` to `a11.jpg` and a video of 12 seconds. The
//! user lets the app see them, unless the file `gallery-answer` says "no" or "some".

use std::{fs, path::Path};

use nsh_core::prelude::*;

use super::{Access, Copied, Item};

pub(super) const AVAILABLE: bool = true;

pub(super) async fn ask() -> Access {
    let said = data_dir().and_then(|dir| fs::read_to_string(dir.join("gallery-answer")).ok());
    match said.as_deref() {
        Some("no") => Access::Refused,
        Some("some") => Access::Picked,
        _ => Access::All,
    }
}

pub(super) fn allowed(before: Access) -> Access {
    before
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
    fs::write(to, nsh_core::image::rgba_png(1, 1, &[200; 4])).is_ok()
}

pub(super) fn copy(item: &Item, to: &Path) -> Option<Copied> {
    fs::write(to, item.name.as_bytes()).ok()?;
    Some(Copied { mime: item.mime.clone(), sides: (!item.is_video()).then_some((4.0, 3.0)) })
}
