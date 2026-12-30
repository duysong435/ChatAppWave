//! Videos: files the app can show. To the server they are files whose type
//! says so, with a size in pixels.

use std::path::{Path, PathBuf};

use super::system;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Clip {
    pub(crate) width: f64,
    pub(crate) height: f64,
    pub(crate) seconds: f64,
}

/// What the video at this path is; `None` when it cannot be shown.
pub(super) async fn probe(video: PathBuf) -> Option<Clip> {
    on_thread(move || system::probe(&video)).await.flatten()
}

/// The picture shown for the video at this path, made the first time.
pub(super) async fn poster(video: PathBuf) -> Option<PathBuf> {
    on_thread(move || {
        let poster = poster_of(&video);
        (poster.exists() || system::poster(&video, &poster)).then_some(poster)
    })
    .await
    .flatten()
}

/// Writes the video at `from` to `to`, smaller: at most about `bytes`. Whether
/// that worked.
pub(super) async fn shrink(from: PathBuf, to: PathBuf, bytes: u64) -> bool {
    on_thread(move || system::shrink(&from, &to, bytes)).await == Some(true)
}

pub(super) fn poster_of(video: &Path) -> PathBuf {
    video.with_extension("jpg")
}

pub(super) async fn on_thread<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (sender, answer) = async_channel::bounded(1);
    std::thread::spawn(move || {
        let _ = sender.try_send(work());
    });
    answer.recv().await.ok()
}
