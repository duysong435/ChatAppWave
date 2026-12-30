//! What the files of messages take on the device: how much, how much they may,
//! and removing them. The server still has them, so they come back when seen.

use std::{
    collections::HashMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

use nsh_core::storage::Storage;

use super::{files, folder, video};

const KEY: &str = "kept-megabytes";
/// In megabytes; the files used longest ago go when the app starts.
pub(crate) const LIMITS: [(u64, &str); 4] = [(200, "200 MB"), (500, "500 MB"), (1024, "1 GB"), (5120, "5 GB")];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Sort {
    Pictures,
    /// Both are MP4: the first bytes do not tell a video from a recording.
    Clips,
    Others,
}

pub(crate) fn limit() -> u64 {
    let saved = Storage::get_item(KEY).and_then(|saved| saved.parse().ok());
    saved.filter(|saved| LIMITS.iter().any(|(limit, _)| limit == saved)).unwrap_or(LIMITS[0].0)
}

pub(crate) fn set_limit(megabytes: u64) {
    if Storage::set_item(KEY, &megabytes.to_string()).is_err() {
        log::error!("the limit could not be saved");
    }
}

/// The bytes of each sort. The files of `unsent` messages are nowhere else and
/// do not count: they cannot be removed.
pub(crate) async fn sizes(unsent: Vec<String>) -> HashMap<Sort, u64> {
    let Some(folder) = folder() else {
        return HashMap::new();
    };
    let found = video::on_thread(move || {
        let mut sizes = HashMap::new();
        for (_, sort, bytes) in all(&folder, &unsent) {
            *sizes.entry(sort).or_default() += bytes;
        }
        sizes
    });
    found.await.unwrap_or_default()
}

/// Removes the files of one sort.
pub(crate) async fn remove(sort: Sort, unsent: Vec<String>) {
    let Some(folder) = folder() else {
        return;
    };
    let gone = video::on_thread(move || {
        let of_sort = all(&folder, &unsent).into_iter().filter(|(_, of, _)| *of == sort);
        let gone = of_sort.filter(|(path, ..)| fs::remove_file(path).is_ok());
        gone.map(|(path, ..)| id_of(&path)).collect::<Vec<_>>()
    });
    let gone = gone.await.unwrap_or_default();
    files().update(|files| {
        for id in &gone {
            files.known.remove(id);
            files.posters.remove(id);
        }
    });
}

/// The path, sort and bytes of every file that may go.
fn all(folder: &Path, unsent: &[String]) -> Vec<(PathBuf, Sort, u64)> {
    let known = fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|entry| {
        let path = entry.path();
        // One half written belongs to whoever writes it.
        if path.extension().is_some_and(|of| of == "part") || unsent.contains(&id_of(&path)) {
            return None;
        }
        // The picture of a video goes with it.
        let sort = if path.extension().is_some() { Sort::Clips } else { sort_of(&path) };
        Some((path, sort, entry.metadata().ok()?.len()))
    });
    known.collect()
}

fn id_of(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

fn sort_of(path: &Path) -> Sort {
    let mut head = [0; 12];
    if fs::File::open(path).and_then(|mut file| file.read_exact(&mut head)).is_err() {
        return Sort::Others;
    }
    match &head {
        [0xff, 0xd8, 0xff, ..] | [0x89, b'P', b'N', b'G', ..] | [b'G', b'I', b'F', b'8', ..] => Sort::Pictures,
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P'] => Sort::Pictures,
        [_, _, _, _, b'f', b't', b'y', b'p', brand @ ..] => match brand {
            b"heic" | b"heix" | b"mif1" | b"avif" => Sort::Pictures,
            _ => Sort::Clips,
        },
        [0x1a, 0x45, 0xdf, 0xa3, ..] => Sort::Clips,
        _ => Sort::Others,
    }
}
