//! What another app shares to this one: words and files, held until the user
//! chose who gets them (the page `pages::share`).

use std::{fs, path::{Path, PathBuf}};

use nsh_core::{
    element::{next_open_files, next_open_text},
    image::ImageData,
    picker::{PickedFile, mime_for_file},
    prelude::*,
    time::unix_ms,
};

use crate::{
    media,
    nav::{self, Route},
    supabase::db::Kind,
};

/// Files of one share come one by one; those later than this are another's.
const TOGETHER_MS: f64 = 3_000.0;
/// Where the system's copies of shared files are. A file from elsewhere is
/// the user's own, which is never removed.
const COPIES: &str = "nsh-shared-files";

#[derive(Clone, Default)]
struct Share {
    text: String,
    files: Vec<PathBuf>,
    /// Empty files, and those larger than the server takes.
    unfit: usize,
    came: f64,
}

fn state() -> Signal<Share> {
    global::<Share>()
}

/// Hears of shares while its owner lives; those from before wait for it.
pub(crate) fn run() {
    spawn(async {
        loop {
            let shared = next_open_text().await;
            receive(&with_subject(&shared.text, &shared.subject), Vec::new());
        }
    });
    spawn(async {
        loop {
            let files = next_open_files().await;
            receive("", files);
        }
    });
}

/// A page's title is in the subject, its address in the text.
fn with_subject(text: &str, subject: &str) -> String {
    if subject.is_empty() || text.contains(subject) {
        text.to_owned()
    } else {
        format!("{subject}\n{text}")
    }
}

pub(crate) fn receive(text: &str, files: Vec<PathBuf>) {
    let now = unix_ms();
    if now - state().with_untracked(|share| share.came) > TOGETHER_MS {
        forget();
    }
    state().update(|share| {
        share.came = now;
        if !text.is_empty() {
            text.clone_into(&mut share.text);
        }
        for file in files {
            let size = fs::metadata(&file).map_or(0, |about| about.len());
            let name = file.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            if (1..=media::most_bytes(&name)).contains(&size) {
                share.files.push(file);
            } else {
                share.unfit += 1;
                remove(&file);
            }
        }
    });
    dismiss_keyboard();
    nav::push(Route::Share);
}

/// What there is to send, in words (tracked where it is read).
pub(crate) fn says() -> String {
    state().with(|share| {
        let files = match share.files.len() {
            0 => None,
            1 => share.files[0].file_name().map(|name| name.to_string_lossy().into_owned()),
            count => Some(tr!("{count} file", count)),
        };
        let text = (!share.text.is_empty()).then(|| share.text.replace('\n', " "));
        files.into_iter().chain(text).collect::<Vec<_>>().join(" · ")
    })
}

pub(crate) fn unfit() -> usize {
    state().with(|share| share.unfit)
}

/// The words and the files, which are gone from here then.
pub(crate) fn take() -> (String, Vec<(PickedFile, Kind)>) {
    let Share { text, files, .. } = state().get_untracked();
    let files = files.iter().filter_map(|path| read(path)).collect();
    forget();
    (text, files)
}

fn read(path: &Path) -> Option<(PickedFile, Kind)> {
    let bytes = fs::read(path).ok()?;
    let name = path.file_name()?.to_string_lossy().into_owned();
    let mime = media::video_type(&name).unwrap_or_else(|| mime_for_file(&name, &bytes));
    let kind = match mime {
        "image/jpeg" | "image/png" | "image/gif" | "image/webp" => Kind::Image,
        _ => Kind::File,
    };
    Some((PickedFile::new(name, mime, ImageData::new(bytes)), kind))
}

/// The user sent it, or did not want to.
pub(crate) fn forget() {
    let Share { files, .. } = state().get_untracked();
    files.iter().for_each(|file| remove(file));
    state().set(Share::default());
}

fn remove(file: &Path) {
    if file.components().any(|part| part.as_os_str() == COPIES) {
        let _ = fs::remove_file(file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_title_of_a_page_goes_with_its_address() {
        assert_eq!(with_subject("https://a.vn", "Trang A"), "Trang A\nhttps://a.vn");
        assert_eq!(with_subject("Trang A https://a.vn", "Trang A"), "Trang A https://a.vn");
        assert_eq!(with_subject("chào", ""), "chào");
    }

    #[test]
    fn only_the_copies_of_the_system_are_removed() {
        let dir = std::env::temp_dir().join(format!("chatwave-share-{}", uuid::Uuid::new_v4()));
        let copies = dir.join(COPIES);
        fs::create_dir_all(&copies).unwrap();
        let (own, copy) = (dir.join("a.txt"), copies.join("a.txt"));
        for file in [&own, &copy] {
            fs::write(file, "x").unwrap();
            remove(file);
        }
        assert!(own.exists() && !copy.exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
