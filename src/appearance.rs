//! Light or dark, as the user chose it on this device. It outlasts signing
//! out: it says nothing about the account.

use nsh_core::{platform::Appearance, prelude::*, storage::Storage};

const KEY: &str = "appearance";

/// Each choice: how it is saved, and its name.
pub(crate) const CHOICES: [(Appearance, &str, &str); 3] = [
    (Appearance::System, "system", "Theo hệ thống"),
    (Appearance::Light, "light", "Sáng"),
    (Appearance::Dark, "dark", "Tối"),
];

#[derive(Clone, Default)]
struct Chosen(Appearance);

pub(crate) fn chosen() -> Appearance {
    global::<Chosen>().with(|chosen| chosen.0)
}

/// The name of the choice.
pub(crate) fn label() -> &'static str {
    let chosen = chosen();
    CHOICES.iter().find(|(choice, ..)| *choice == chosen).map_or("", |(.., label)| tr!(*label))
}

/// Takes up the choice of an earlier run.
pub(crate) fn restore() {
    let saved = Storage::get_item(KEY);
    let choice = CHOICES.iter().find(|(_, key, _)| saved.as_deref() == Some(*key));
    if let Some((appearance, ..)) = choice {
        show(*appearance);
    }
}

pub(crate) fn choose(appearance: Appearance) {
    show(appearance);
    let key = CHOICES.iter().find(|(choice, ..)| *choice == appearance).map(|(_, key, _)| *key);
    if Storage::set_item(KEY, key.unwrap_or("system")).is_err() {
        log::error!("the appearance could not be saved");
    }
}

fn show(appearance: Appearance) {
    global::<Chosen>().set(Chosen(appearance));
    set_color_scheme(appearance);
}
