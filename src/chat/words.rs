//! What the text of a message holds: names of people, links, or only emoji.

/// Names everybody in a group.
pub(crate) const EVERYONE: &str = "Tất cả";
/// Longer than this after an "@", it is not a name being written.
const NAME: usize = 30;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Piece {
    Plain(String),
    /// With its "@".
    Name(String),
    Link(String),
}

/// What is written of a name: the end of the text, after an "@" that starts a
/// word.
pub(crate) fn naming(text: &str) -> Option<&str> {
    let at = text.rfind('@')?;
    let begun = &text[at + 1..];
    let starts = text[..at].chars().next_back().is_none_or(char::is_whitespace);
    (starts && !begun.contains('\n') && begun.chars().count() <= NAME).then_some(begun)
}

/// The text with the name being written in full.
pub(crate) fn complete(text: &str, name: &str) -> String {
    let before = text.rfind('@').map_or(text, |at| &text[..at]);
    format!("{before}@{name} ")
}

/// Splits a text at the `names` after an "@" and at its links.
pub(crate) fn pieces(text: &str, names: &[String]) -> Vec<Piece> {
    let mut found = Vec::new();
    let mut plain = String::new();
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let starts = plain.chars().next_back().is_none_or(|c| !c.is_alphanumeric());
        let special = starts.then(|| name_at(rest, names).or_else(|| link_at(rest))).flatten();
        let Some(piece) = special else {
            plain.push(first);
            rest = &rest[first.len_utf8()..];
            continue;
        };
        if !plain.is_empty() {
            found.push(Piece::Plain(std::mem::take(&mut plain)));
        }
        let (Piece::Name(piece_text) | Piece::Link(piece_text) | Piece::Plain(piece_text)) = &piece;
        rest = &rest[piece_text.len()..];
        found.push(piece);
    }
    if !plain.is_empty() {
        found.push(Piece::Plain(plain));
    }
    found
}

/// The longest name at the start of `text`: "@Lan Anh" is not "@Lan".
fn name_at(text: &str, names: &[String]) -> Option<Piece> {
    let after = text.strip_prefix('@')?;
    let ends = |name: &str| {
        after.strip_prefix(name).is_some_and(|rest| !rest.chars().next().is_some_and(char::is_alphanumeric))
    };
    let name = names.iter().filter(|name| !name.is_empty() && ends(name)).max_by_key(|name| name.len())?;
    Some(Piece::Name(format!("@{name}")))
}

fn link_at(text: &str) -> Option<Piece> {
    // Keyboards write "Https" at the start of a sentence.
    let scheme = ["https://", "http://"]
        .into_iter()
        .find(|scheme| text.get(..scheme.len()).is_some_and(|start| start.eq_ignore_ascii_case(scheme)))?;
    let link = text.split(char::is_whitespace).next()?;
    // What ends the sentence is not the link's.
    let link = link.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '"', '\'', '”', '»', '…']);
    (link.len() > scheme.len()).then(|| Piece::Link(link.to_owned()))
}

/// Where a link leads, whatever case its scheme is written in.
pub(crate) fn address(link: &str) -> String {
    match link.split_once("://") {
        Some((scheme, rest)) => format!("{}://{rest}", scheme.to_ascii_lowercase()),
        None => link.to_owned(),
    }
}

/// Whether the text is one to three emoji and nothing else.
pub(crate) fn only_emoji(text: &str) -> bool {
    let (mut count, mut letters, mut joined) = (0, 0, false);
    for letter in text.trim().chars() {
        match u32::from(letter) {
            0x200d => joined = true,
            // How the one before looks.
            0xfe0f | 0x1f3fb..=0x1f3ff => {}
            // Two make a flag.
            0x1f1e6..=0x1f1ff => letters += 1,
            0x1f000..=0x1faff | 0x2600..=0x27bf | 0x2300..=0x23ff | 0x2b00..=0x2bff => {
                count += usize::from(!joined);
                joined = false;
            }
            _ => return false,
        }
    }
    (1..=3).contains(&(count + letters / 2)) && letters % 2 == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> Vec<String> {
        vec!["Lan".to_owned(), "Lan Anh".to_owned(), EVERYONE.to_owned()]
    }

    #[test]
    fn a_name_is_written_after_an_at() {
        assert_eq!(naming("@"), Some(""));
        assert_eq!(naming("chào @La"), Some("La"));
        assert_eq!(naming("a@b.vn"), None);
        assert_eq!(naming("@Lan\nxong"), None);
        assert_eq!(naming("chào"), None);
        assert_eq!(complete("chào @La", "Lan Anh"), "chào @Lan Anh ");
    }

    #[test]
    fn names_and_links_are_told_from_words() {
        let plain = |text: &str| Piece::Plain(text.to_owned());
        assert_eq!(pieces("chào", &names()), [plain("chào")]);
        assert_eq!(
            pieces("@Lan Anh, @Lan ơi (@Tất cả)", &names()),
            [
                Piece::Name("@Lan Anh".to_owned()),
                plain(", "),
                Piece::Name("@Lan".to_owned()),
                plain(" ơi ("),
                Piece::Name("@Tất cả".to_owned()),
                plain(")"),
            ]
        );
        assert_eq!(pieces("@Lanh a@Lan", &names()), [plain("@Lanh a@Lan")]);
        assert_eq!(
            pieces("xem https://a.vn/b?c=1. nhé", &[]),
            [plain("xem "), Piece::Link("https://a.vn/b?c=1".to_owned()), plain(". nhé")]
        );
        assert_eq!(pieces("https:// không", &[]), [plain("https:// không")]);
        assert_eq!(pieces("Https://a.vn/B", &[]), [Piece::Link("Https://a.vn/B".to_owned())]);
        assert_eq!(address("Https://a.vn/B"), "https://a.vn/B");
        assert_eq!(pieces("httpsđây://a", &[]), [plain("httpsđây://a")]);
    }

    #[test]
    fn a_few_emoji_alone_are_shown_large() {
        for few in ["👍", "❤️", "👍🏽", "👨‍👩‍👧", "🇻🇳", " 😂😂😂 "] {
            assert!(only_emoji(few), "{few}");
        }
        for other in ["", "ok 👍", "😂😂😂😂", "1", "🇻"] {
            assert!(!only_emoji(other), "{other}");
        }
    }
}
