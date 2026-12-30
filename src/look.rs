//! The colors of a conversation, which everyone in it sees. The server keeps
//! the key; one it does not know here (from a newer app) looks as usual.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::ui;

/// The colors of a theme. The pairs are for light and dark.
#[derive(Debug, PartialEq)]
struct Colors {
    key: &'static str,
    /// The user's own bubbles, from corner to corner; under white text.
    wave: (u32, u32),
    /// Icons and names on the page.
    strong: (u32, u32),
    /// Behind the bubbles.
    page: (u32, u32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Look {
    pub(crate) label: &'static str,
    /// `None`: the app's own.
    colors: Option<&'static Colors>,
}

const fn look(label: &'static str, colors: &'static Colors) -> Look {
    Look { label, colors: Some(colors) }
}

/// Every theme, as the server's `set_theme` knows them.
pub(crate) const LOOKS: [Look; 8] = [
    Look { label: "Mặc định", colors: None },
    look("Đại dương", &Colors {
        key: "ocean",
        wave: (0x001c_6bd8, 0x005a_3fd6),
        strong: (0x001f_62cc, 0x007d_b2ff),
        page: (0x00ea_f1fc, 0x0009_0f18),
    }),
    look("Oải hương", &Colors {
        key: "lavender",
        wave: (0x0095_3fd1, 0x005b_3fd0),
        strong: (0x007a_3fc4, 0x00c3_a0ff),
        page: (0x00f3_eefb, 0x000f_0b17),
    }),
    look("Hoa hồng", &Colors {
        key: "rose",
        wave: (0x00d1_2a6a, 0x009a_329e),
        strong: (0x00bd_255c, 0x00ff_8fb8),
        page: (0x00fc_eef3, 0x0016_0b10),
    }),
    look("Hoàng hôn", &Colors {
        key: "sunset",
        wave: (0x00c2_4a12, 0x00b8_2560),
        strong: (0x00b0_4218, 0x00ff_a37d),
        page: (0x00fc_f1ea, 0x0015_0d09),
    }),
    look("Rừng xanh", &Colors {
        key: "forest",
        wave: (0x002a_7d3a, 0x000f_6459),
        strong: (0x0026_753a, 0x007e_d492),
        page: (0x00ed_f5ed, 0x000a_110c),
    }),
    look("Cà phê", &Colors {
        key: "coffee",
        wave: (0x008a_5a32, 0x005e_3d2a),
        strong: (0x007d_4f2a, 0x00dd_b48c),
        page: (0x00f6_f0e8, 0x0012_0e0a),
    }),
    look("Than chì", &Colors {
        key: "graphite",
        wave: (0x004f_6176, 0x0026_313f),
        strong: (0x003f_5166, 0x00a9_bdd3),
        page: (0x00ee_f1f4, 0x000b_0e12),
    }),
];

fn pair((light, dark): (u32, u32)) -> AdaptiveColor {
    AdaptiveColor::new(rgb(light), rgb(dark))
}

impl Look {
    pub(crate) fn of(key: Option<&str>) -> Self {
        LOOKS.into_iter().find(|look| look.key() == key).unwrap_or(LOOKS[0])
    }

    pub(crate) fn key(self) -> Option<&'static str> {
        self.colors.map(|colors| colors.key)
    }

    pub(crate) fn from(self) -> AdaptiveColor {
        self.colors.map_or_else(ui::wave_from, |colors| rgb(colors.wave.0).into())
    }

    pub(crate) fn to(self) -> AdaptiveColor {
        self.colors.map_or_else(ui::wave_to, |colors| rgb(colors.wave.1).into())
    }

    pub(crate) fn strong(self) -> AdaptiveColor {
        self.colors.map_or_else(|| theme().primary, |colors| pair(colors.strong))
    }

    /// A quiet background for what is [`strong`](Self::strong).
    pub(crate) fn soft(self) -> AdaptiveColor {
        self.colors.map_or_else(|| theme().accent, |colors| pair(colors.strong).opacity(0.14))
    }

    pub(crate) fn page(self) -> AdaptiveColor {
        self.colors.map_or_else(|| theme().secondary, |colors| pair(colors.page))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn light_of(color: u32) -> f64 {
        let part = |shift: u32| {
            let c = f64::from((color >> shift) & 0xff) / 255.0;
            if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0)
    }

    fn contrast(a: u32, b: u32) -> f64 {
        let (a, b) = (light_of(a), light_of(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn every_theme_can_be_read() {
        for look in LOOKS {
            assert_eq!(Look::of(look.key()), look);
            let Some(colors) = look.colors else { continue };
            for (name, a, b) in [
                ("from", 0x00ff_ffff, colors.wave.0),
                ("to", 0x00ff_ffff, colors.wave.1),
                ("light", colors.strong.0, colors.page.0),
                ("dark", colors.strong.1, colors.page.1),
            ] {
                assert!(contrast(a, b) >= 4.5, "{} {name}: {}", look.label, contrast(a, b));
            }
        }
        assert_eq!(Look::of(Some("later")), LOOKS[0]);
    }

    /// What `theme.json` puts words of one color on, in both appearances.
    #[test]
    fn the_app_can_be_read() {
        const PAIRS: [(&str, &[&str]); 9] = [
            ("foreground", &["background", "card", "unread", "muted", "accent"]),
            ("muted-foreground", &["background", "card", "unread"]),
            ("primary", &["background", "card", "unread", "accent"]),
            ("accent-foreground", &["accent"]),
            ("destructive", &["background", "card"]),
            ("primary-foreground", &["primary"]),
            ("quiet-foreground", &["quiet"]),
            ("wave-foreground", &["wave-from", "wave-to"]),
            ("background", &["destructive"]),
        ];
        let theme: serde_json::Value = serde_json::from_str(include_str!("../theme.json")).unwrap();
        for appearance in ["light", "dark"] {
            let color = |name: &str| {
                let hex = theme["cssVars"][appearance][name].as_str().unwrap_or_else(|| panic!("no {name}"));
                u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap()
            };
            for (ink, papers) in PAIRS {
                for paper in papers {
                    let contrast = contrast(color(ink), color(paper));
                    assert!(contrast >= 4.5, "{appearance}: {ink} on {paper}: {contrast}");
                }
            }
        }
    }
}
