//! Messages that show as a card: a place, or a person. They are words and a
//! link, so that versions without cards show something that can be opened.

use super::words;
use crate::{invite, language, nearby::Place};

const PLACE: &str = "📍 Vị trí";
/// Google's documented address of a place: its app opens it, or any browser.
const MAP: &str = "https://www.google.com/maps/search/?api=1&query=";
const PERSON: &str = "👤 ";

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Card {
    Place(Place),
    Person { name: String, username: String },
}

pub(crate) fn map(Place { lat, lon }: Place) -> String {
    // A meter is enough.
    format!("{MAP}{lat:.5},{lon:.5}")
}

pub(super) fn place(place: Place) -> String {
    format!("{PLACE}\n{}", map(place))
}

pub(super) fn person(name: &str, username: &str) -> String {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("{PERSON}{name}\n{}", invite::link_to_person(username))
}

/// The card these words are, if nothing else is in them.
pub(crate) fn of(body: &str) -> Option<Card> {
    let (title, link) = body.split_once('\n')?;
    if title == PLACE {
        let (lat, lon) = link.strip_prefix(MAP)?.split_once(',')?;
        let (lat, lon) = (lat.parse().ok()?, lon.parse().ok()?);
        let on_earth = f64::abs(lat) <= 90.0 && f64::abs(lon) <= 180.0;
        return on_earth.then_some(Card::Place(Place { lat, lon }));
    }
    let name = title.strip_prefix(PERSON).filter(|name| !name.trim().is_empty())?;
    let username = invite::person_of(link)?;
    Some(Card::Person { name: name.to_owned(), username: username.to_owned() })
}

/// A message's words in one line: without marks, and of a card its title.
pub(crate) fn in_line(body: &str) -> String {
    match of(body) {
        Some(Card::Place(_)) => tr!(PLACE).to_owned(),
        Some(_) => body.lines().next().unwrap_or_default().to_owned(),
        None => language::line(&words::unmarked(body)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_are_read_back() {
        let here = Place { lat: 10.776_91, lon: -106.700_99 };
        assert_eq!(of(&place(here)), Some(Card::Place(here)));
        let card = Card::Person { name: "Lan Anh".to_owned(), username: "lan_99".to_owned() };
        assert_eq!(of(&person("Lan \n Anh", "lan_99")), Some(card));
        assert_eq!(in_line(&place(here)), "📍 Vị trí");
        assert_eq!(in_line("*a*\nb"), "a\nb");
    }

    #[test]
    fn other_words_are_no_card() {
        for other in [
            "📍 Vị trí",
            "📍 Vị trí\nhttps://a.vn/?query=1,2",
            &format!("📍 Vị trí\n{MAP}91,2"),
            &format!("📍 Vị trí\n{MAP}NaN,2"),
            &format!("📍 Vị trí\n{MAP}1,2 xem"),
            "👤 Lan\nhttps://a.vn",
            "Lan\nchatwave://user/lan",
        ] {
            assert_eq!(of(other), None, "{other}");
        }
    }
}
