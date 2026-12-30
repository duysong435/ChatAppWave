//! Who made the pictures of Wave's packs, which their licenses ask to say
//! where the pictures are. `supabase/stickers/CREDITS.md` has the same.

use super::Pack;

#[derive(Debug)]
pub(crate) enum License {
    /// At an address.
    At(&'static str, &'static str),
    /// Asks for all of its words.
    Whole(&'static str, &'static str),
}

#[derive(Debug)]
pub(crate) struct Credit {
    pub(crate) by: &'static str,
    /// Where they come from.
    pub(crate) source: &'static str,
    pub(crate) license: License,
}

const CC_BY: License = License::At("CC BY 4.0", "https://creativecommons.org/licenses/by/4.0/");
const CC0: License = License::At("CC0 1.0", "https://creativecommons.org/publicdomain/zero/1.0/");

const FLUENT: Credit = Credit {
    by: "Fluent Emoji của Microsoft",
    source: "https://github.com/microsoft/fluentui-emoji",
    license: License::Whole("MIT", include_str!("../../supabase/stickers/LICENSE")),
};
const GOPHER: Credit = Credit {
    by: "Hình của Maria Letta (CC0), theo nhân vật Go gopher của Renee French",
    source: "https://github.com/MariaLetta/free-gophers-pack",
    license: CC_BY,
};
const NOTO: Credit = Credit {
    by: "Animated Noto Emoji của Google",
    source: "https://googlefonts.github.io/noto-emoji-animation/",
    license: CC_BY,
};
const FERRIS: Credit = Credit {
    by: "Hình của Maria Letta",
    source: "https://github.com/MariaLetta/free-ferris-pack",
    license: CC0,
};
const SMOL_FRENS: Credit = Credit {
    by: "Smol Frens Animal Sprites của TheWiseHedgehog",
    source: "https://thewisehedgehog.itch.io/sfas",
    license: CC_BY,
};
const KAWAII: Credit = Credit {
    by: "react-kawaii của Elizabet, tức Miuki Miu",
    source: "https://github.com/elizabetdev/react-kawaii",
    license: License::Whole("MIT", include_str!("../../supabase/stickers/LICENSE-react-kawaii")),
};
const GLITCH: Credit = Credit {
    by: "Hình trong game Glitch của Tiny Speck",
    source: "https://github.com/tinyspeck/glitch-items",
    license: CC0,
};
const DOGS: Credit = Credit {
    by: "Pet Dogs Pack của LuizMelo",
    source: "https://luizmelo.itch.io/pet-dogs-pack",
    license: CC0,
};

/// None for a pack that a user shared, or that is newer than the app.
pub(crate) fn of(pack: &Pack) -> Option<&'static Credit> {
    // Wave's are numbered, as the migrations have them.
    let number = pack.id.strip_prefix("00000000-0000-4000-8000-0000000000").filter(|_| pack.author_id.is_none())?;
    Some(match u8::from_str_radix(number, 16).ok()? {
        0x0a..=0x11 => &FLUENT,
        0x12 => &GOPHER,
        0x13 | 0x14 => &NOTO,
        0x15 => &FERRIS,
        0x16 => &SMOL_FRENS,
        0x17 => &KAWAII,
        0x18 => &GLITCH,
        0x19 => &DOGS,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every pack that a migration adds, and what it says of itself.
    #[test]
    fn every_pack_of_wave_says_who_made_it() {
        let sql = [
            include_str!("../../supabase/migrations/20261231010000_sticker_store.sql"),
            include_str!("../../supabase/migrations/20261231020000_more_sticker_packs.sql"),
        ];
        let packs = sql.iter().flat_map(|sql| sql.lines()).filter_map(|line| line.strip_prefix("  ('00000000-"));
        let packs = packs.map(|line| {
            let mut parts = line.split('\'');
            let id = format!("00000000-{}", parts.next().unwrap());
            Pack { id, title: parts.nth(1).unwrap().to_owned(), ..Pack::default() }
        });
        let packs = packs.collect::<Vec<_>>();
        assert_eq!(packs.len(), 16);
        for pack in &packs {
            assert!(of(pack).is_some(), "{}", pack.title);
        }
        let by = |title: &str| of(packs.iter().find(|pack| pack.title == title).unwrap()).unwrap().by;
        assert!(by("Sóc đất lắm trò").contains("Renee French"));
        assert!(by("Mặt thú biểu cảm").contains("Google") && by("Muông thú tung tăng").contains("Google"));
        assert!(by("Vườn thú pixel").contains("TheWiseHedgehog") && by("Hội tí hon má hồng").contains("Miuki Miu"));
        let shared = Pack { author_id: Some("u2".to_owned()), ..packs[8].clone() };
        assert!(of(&shared).is_none());
    }
}
