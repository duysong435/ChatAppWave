//! What the text of a message holds: names of people, links, words in another
//! style, or only emoji.

/// Names everybody in a group, in the languages of the app: who reads it may have
/// another than who wrote it.
pub(crate) const EVERYONE: [&str; 2] = ["Tất cả", "Everyone"];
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

/// How some words of a message look. Marks around them say it, as in other
/// apps; apps from before show the marks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Style {
    pub(crate) bold: bool,
    pub(crate) italic: bool,
    pub(crate) strike: bool,
    pub(crate) mono: bool,
    /// Covered until the reader asks for it.
    pub(crate) secret: bool,
}

/// The marks the app writes, and then the longer forms people know.
pub(crate) const BOLD: &str = "*";
pub(crate) const ITALIC: &str = "_";
pub(crate) const STRIKE: &str = "~";
pub(crate) const MONO: &str = "`";
pub(crate) const SECRET: &str = "||";
const MARKS: [&str; 7] = [SECRET, "**", "~~", BOLD, ITALIC, STRIKE, MONO];

/// What stands for a covered letter.
const COVER: char = '▒';

impl Style {
    fn with(mut self, mark: &str) -> Self {
        match mark {
            SECRET => self.secret = true,
            BOLD | "**" => self.bold = true,
            ITALIC => self.italic = true,
            STRIKE | "~~" => self.strike = true,
            _ => self.mono = true,
        }
        self
    }
}

/// Splits a text into parts of one style each, without the marks.
fn spans(text: &str, style: Style, found: &mut Vec<(Style, String)>) {
    let mut plain = String::new();
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let starts = plain.chars().next_back().is_none_or(|c| !c.is_alphanumeric());
        // An address may hold marks of its own.
        if starts && let Some(Piece::Link(link)) = link_at(rest) {
            rest = &rest[link.len()..];
            plain.push_str(&link);
            continue;
        }
        let marked = starts.then(|| MARKS.iter().find_map(|mark| Some((*mark, between(rest, mark)?)))).flatten();
        let Some((mark, inner)) = marked else {
            plain.push(first);
            rest = &rest[first.len_utf8()..];
            continue;
        };
        if !plain.is_empty() {
            found.push((style, std::mem::take(&mut plain)));
        }
        rest = &rest[inner.len() + 2 * mark.len()..];
        let style = style.with(mark);
        if style.mono {
            // Nothing in it is a mark.
            found.push((style, inner.to_owned()));
        } else {
            spans(inner, style, found);
        }
    }
    if !plain.is_empty() {
        found.push((style, plain));
    }
}

/// What `text` holds between a mark it starts with and the same one again: on
/// one line, with no space inside the marks and no letter after them.
fn between<'a>(text: &'a str, mark: &str) -> Option<&'a str> {
    let after = text.strip_prefix(mark)?;
    let line = after.lines().next()?;
    if line.starts_with(|c: char| c.is_whitespace() || mark.contains(c)) {
        return None;
    }
    line.match_indices(mark).map(|(at, _)| at).find_map(|at| {
        let closes = !line[..at].ends_with(char::is_whitespace)
            && !after[at + mark.len()..].starts_with(char::is_alphanumeric);
        closes.then(|| &line[..at])
    })
}

/// As [`pieces`], with how each looks.
pub(crate) fn styled(text: &str, names: &[String]) -> Vec<(Style, Piece)> {
    let mut parts = Vec::new();
    spans(text, Style::default(), &mut parts);
    parts.iter().flat_map(|(style, part)| pieces(part, names).into_iter().map(|piece| (*style, piece))).collect()
}

/// The words alone, for where a message is told in one line; what is covered
/// stays so.
pub(crate) fn unmarked(text: &str) -> String {
    let mut parts = Vec::new();
    spans(text, Style::default(), &mut parts);
    parts.into_iter().map(|(style, part)| if style.secret { cover(&part) } else { part }).collect()
}

pub(crate) fn cover(text: &str) -> String {
    text.chars().map(|c| if c.is_whitespace() { c } else { COVER }).collect()
}

/// Puts a mark around what is selected, counted in UTF-16 units, or takes it off
/// again. `None`: nothing but space is selected.
pub(crate) fn mark(text: &str, start: u32, end: u32, mark: &str) -> Option<String> {
    let byte = |units: u32| {
        let mut left = units as usize;
        text.char_indices().find_map(|(at, c)| {
            if left == 0 {
                return Some(at);
            }
            left = left.saturating_sub(c.len_utf16());
            None
        })
        .unwrap_or(text.len())
    };
    let (start, end) = (byte(start), byte(end));
    let selected = text.get(start..end)?;
    let start = start + (selected.len() - selected.trim_start().len());
    let words = selected.trim();
    let end = start + words.len();
    if words.is_empty() {
        return None;
    }
    let (before, after) = (&text[..start], &text[end..]);
    if let (Some(before), Some(after)) = (before.strip_suffix(mark), after.strip_prefix(mark)) {
        return Some(format!("{before}{words}{after}"));
    }
    // A mark ends with its line.
    let lines: Vec<String> = words
        .split('\n')
        .map(|line| if line.trim().is_empty() { line.to_owned() } else { format!("{mark}{}{mark}", line.trim()) })
        .collect();
    Some(format!("{before}{}{after}", lines.join("\n")))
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
        vec!["Lan".to_owned(), "Lan Anh".to_owned(), EVERYONE[0].to_owned()]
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

    fn shown(text: &str) -> Vec<(Style, String)> {
        let mut found = Vec::new();
        spans(text, Style::default(), &mut found);
        found
    }

    #[test]
    fn marks_change_how_words_look() {
        let plain = |text: &str| (Style::default(), text.to_owned());
        let with = |marks: &[&str], text: &str| {
            (marks.iter().fold(Style::default(), |style, mark| style.with(mark)), text.to_owned())
        };
        assert_eq!(shown("một *hai* ba"), [plain("một "), with(&[BOLD], "hai"), plain(" ba")]);
        assert_eq!(shown("**hai**"), [with(&[BOLD], "hai")]);
        assert_eq!(shown("_một *hai*_"), [with(&[ITALIC], "một "), with(&[ITALIC, BOLD], "hai")]);
        assert_eq!(shown("~cũ~, `a*b*`"), [with(&[STRIKE], "cũ"), plain(", "), with(&[MONO], "a*b*")]);
        assert_eq!(shown("kết: ||A thắng||!"), [plain("kết: "), with(&[SECRET], "A thắng"), plain("!")]);
        for same in ["2 * 3 * 4", "tên_file_dài", "*mở", "* a *", "*a\nb*", "||", "****", "https://a.vn/_x_/b", "a*b*"] {
            assert_eq!(shown(same), [plain(same)], "{same}");
        }
        assert_eq!(styled("*@Lan*", &names()), [(Style::default().with(BOLD), Piece::Name("@Lan".to_owned()))]);
        assert_eq!(unmarked("*Chào* ||bí mật||"), "Chào ▒▒ ▒▒▒");
    }

    #[test]
    fn a_mark_goes_around_the_selection_and_off_again() {
        assert_eq!(mark("một hai ba", 4, 8, BOLD).as_deref(), Some("một *hai* ba"));
        assert_eq!(mark("một *hai* ba", 5, 8, BOLD).as_deref(), Some("một hai ba"));
        // An emoji is two units.
        assert_eq!(mark("😀 hai", 3, 6, SECRET).as_deref(), Some("😀 ||hai||"));
        assert_eq!(mark("a\nb", 0, 3, ITALIC).as_deref(), Some("_a_\n_b_"));
        assert_eq!(mark("a  b", 1, 3, BOLD), None);
        assert_eq!(mark("ngắn", 2, 90, BOLD).as_deref(), Some("ng*ắn*"));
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
