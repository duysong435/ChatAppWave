//! Where no file is saved. Tests find it among the app's own.

pub(crate) const AVAILABLE: bool = cfg!(test);

pub(super) async fn save(name: String, _: &'static str, bytes: Vec<u8>) -> bool {
    let folder = nsh_core::prelude::data_dir().filter(|_| AVAILABLE);
    folder.is_some_and(|folder| std::fs::write(folder.join(name), bytes).is_ok())
}
