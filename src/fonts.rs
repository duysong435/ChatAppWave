//! The typefaces for words on pictures, each with every letter of Vietnamese. They
//! are read only once somebody writes: at the start they would hold the app up.
//! All are under the SIL Open Font License (`fonts/OFL.txt`).

use nsh_core::prelude::*;

pub(crate) struct Face {
    /// What the font calls itself, which the user sees too.
    pub(crate) family: &'static str,
    /// The only one there is in the file.
    pub(crate) weight: u16,
    /// None: the app's own, which is there from the start.
    file: Option<&'static [u8]>,
}

macro_rules! face {
    ($family:literal, $weight:literal, $file:literal) => {
        Face { family: $family, weight: $weight, file: Some(include_bytes!(concat!("fonts/", $file, ".ttf"))) }
    };
}

pub(crate) static FACES: [Face; 19] = [
    Face { family: "Be Vietnam Pro", weight: 700, file: None },
    face!("Pacifico", 400, "Pacifico-Regular"),
    face!("Lobster", 400, "Lobster-Regular"),
    face!("Great Vibes", 400, "GreatVibes-Regular"),
    face!("Charm", 700, "Charm-Bold"),
    face!("Charmonman", 700, "Charmonman-Bold"),
    face!("Patrick Hand", 400, "PatrickHand-Regular"),
    face!("Sriracha", 400, "Sriracha-Regular"),
    face!("Mali", 700, "Mali-Bold"),
    face!("Yeseva One", 400, "YesevaOne-Regular"),
    face!("Anton", 400, "Anton-Regular"),
    face!("Bangers", 400, "Bangers-Regular"),
    face!("Paytone One", 400, "PaytoneOne-Regular"),
    face!("Sigmar One", 400, "SigmarOne-Regular"),
    face!("Alfa Slab One", 400, "AlfaSlabOne-Regular"),
    face!("Bungee", 400, "Bungee-Regular"),
    face!("Bungee Shade", 400, "BungeeShade-Regular"),
    face!("Saira Stencil One", 400, "SairaStencilOne-Regular"),
    face!("VT323", 400, "VT323-Regular"),
];

#[derive(Clone, Copy, Default, PartialEq)]
struct Read {
    begun: bool,
    /// How many are there.
    count: usize,
}

/// Has the platform read them, one after the other, unless it did.
pub(crate) fn read() {
    let state = global::<Read>();
    if state.get_untracked().begun {
        return;
    }
    state.update(|read| read.begun = true);
    // The next picture needs them too.
    Owner::detached().run(|| {
        spawn(async move {
            for face in &FACES {
                if let Some(file) = face.file
                    && let Err(error) = register_font(file).await
                {
                    log::warn!("the font {} is not there: {error}", face.family);
                }
                state.update(|read| read.count += 1);
            }
        });
    });
}

/// How many were read: what is drawn with one is drawn again as they come (tracked).
pub(crate) fn count() -> usize {
    global::<Read>().get().count
}
