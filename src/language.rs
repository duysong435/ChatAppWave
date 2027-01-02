//! The language of the app: Vietnamese, which its texts are written in, or
//! English. `tr!("Đăng nhập")` is that text in the language that shows, from the
//! table in `language/english.rs`. As the user chose it on this device, or as the
//! phone has it. It outlasts signing out.

/// A text in the language that shows. With values, `{name}` in it is the value of
/// that name, and `{0}` the first one, whatever it is:
/// `tr!("{name} đã xem {0} ảnh", count(), name)`. In English, a text in two forms,
/// "{0} photo|{0} photos", takes the first where the first value is one.
macro_rules! tr {
    ($text:expr) => {
        $crate::language::text($text)
    };
    ($text:expr, $($value:expr),+ $(,)?) => {
        $crate::language::fill($text, &[$((stringify!($value), &$value as &dyn ::std::fmt::Display)),+])
    };
}

mod english;
mod server;

pub(crate) use server::{call, event, line, title};

use std::{
    collections::HashMap,
    fmt::{Display, Write},
    sync::LazyLock,
};

use nsh_core::{platform::Locale, prelude::*, storage::Storage};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Language {
    #[default]
    Vietnamese,
    English,
}

const KEY: &str = "language";

/// Each choice: how it is saved, and its name. Without a language: the phone's.
/// Languages have the name their own speakers give them.
pub(crate) const CHOICES: [(Option<Language>, &str, &str); 3] = [
    (None, "system", "Theo hệ thống"),
    (Some(Language::Vietnamese), "vi", "Tiếng Việt"),
    (Some(Language::English), "en", "English"),
];

/// What the user chose, and what shows.
#[derive(Clone, Copy, Default)]
struct Chosen {
    choice: Option<Language>,
    shows: Language,
}

fn state() -> Signal<Chosen> {
    global::<Chosen>()
}

/// The language that shows, for texts: they are also made on threads that have no
/// signals.
#[cfg(not(test))]
mod shown {
    use std::sync::atomic::{AtomicBool, Ordering};

    static ENGLISH: AtomicBool = AtomicBool::new(false);

    pub(super) fn is_english() -> bool {
        ENGLISH.load(Ordering::Relaxed)
    }

    pub(super) fn set(english: bool) {
        ENGLISH.store(english, Ordering::Relaxed);
    }
}

/// Each test has its own.
#[cfg(test)]
mod shown {
    use std::cell::Cell;

    thread_local!(static ENGLISH: Cell<bool> = const { Cell::new(false) });

    pub(super) fn is_english() -> bool {
        ENGLISH.get()
    }

    pub(super) fn set(english: bool) {
        ENGLISH.set(english);
    }
}

pub(crate) fn is_english() -> bool {
    shown::is_english()
}

/// As the server and the Java part name it.
pub(crate) fn code() -> &'static str {
    if is_english() { "en" } else { "vi" }
}

/// What the user chose (tracked).
pub(crate) fn chosen() -> Option<Language> {
    state().with(|state| state.choice)
}

/// What shows (tracked): texts do not change by themselves, so what holds them is
/// made again.
pub(crate) fn shows() -> Language {
    state().with(|state| state.shows)
}

/// The name of the choice (tracked).
pub(crate) fn label() -> &'static str {
    let chosen = chosen();
    CHOICES.iter().find(|(choice, ..)| *choice == chosen).map_or("", |(.., label)| tr!(*label))
}

/// Takes up the choice of an earlier run, and follows the phone without one.
pub(crate) fn restore() {
    let saved = Storage::get_item(KEY);
    let choice = CHOICES.iter().find(|(_, key, _)| saved.as_deref() == Some(*key)).and_then(|(choice, ..)| *choice);
    show(choice);
    effect(move || {
        // Android may tell the same languages after a change of their order, so it is
        // looked at again when the app comes back from the settings, too.
        locale_settings();
        lifecycle();
        let state = state().get_untracked();
        if state.choice.is_none() && by_phone() != state.shows {
            show(None);
        }
    });
}

pub(crate) fn choose(choice: Option<Language>) {
    let key = CHOICES.iter().find(|(other, ..)| *other == choice).map_or("system", |(_, key, _)| *key);
    if Storage::set_item(KEY, key).is_err() {
        log::error!("the language could not be saved");
    }
    show(choice);
}

fn show(choice: Option<Language>) {
    let shows = choice.unwrap_or_else(by_phone);
    shown::set(shows == Language::English);
    // The framework's own words, such as those on a selected text: the phone's own
    // locale where it is in this language, as it also has the region.
    let same = choice.is_none() && platform::phone() == code();
    set_locale(if same { None } else { Locale::parse(code()) });
    platform::tell(code());
    state().set(Chosen { choice, shows });
}

fn by_phone() -> Language {
    // The tests are in Vietnamese, wherever they run.
    if cfg!(test) { Language::Vietnamese } else { of_phone(&platform::phone()) }
}

/// For the first language of the phone: English for all but Vietnamese. Those after
/// it do not count: a phone in French with Vietnamese second gets English.
fn of_phone(first: &str) -> Language {
    if first == "vi" { Language::Vietnamese } else { Language::English }
}

/// The first language as the framework has it.
fn first_told() -> String {
    untracked(locale_settings).languages.first().language().to_owned()
}

// --- Texts ------------------------------------------------------------------

static ENGLISH: LazyLock<HashMap<&str, &str>> = LazyLock::new(|| english::TEXTS.iter().copied().collect());

/// A text without an English one stays as it is.
pub(crate) fn text(vietnamese: &'static str) -> &'static str {
    if is_english() { ENGLISH.get(vietnamese).copied().unwrap_or(vietnamese) } else { vietnamese }
}

/// For a word that is another in English than elsewhere.
pub(crate) fn either(vietnamese: &'static str, english: &'static str) -> &'static str {
    if is_english() { english } else { vietnamese }
}

pub(crate) fn fill(vietnamese: &'static str, values: &[(&str, &dyn Display)]) -> String {
    let mut form = text(vietnamese);
    if let Some((one, more)) = form.split_once('|').filter(|_| is_english()) {
        form = if values.first().is_some_and(|(_, value)| value.to_string() == "1") { one } else { more };
    }
    let mut filled = String::with_capacity(form.len() + 16);
    let mut rest = form;
    while let Some((before, (name, after))) =
        rest.split_once('{').and_then(|(before, after)| Some((before, after.split_once('}')?)))
    {
        filled.push_str(before);
        let value = match name.parse::<usize>() {
            Ok(at) => values.get(at),
            Err(_) => values.iter().find(|(known, _)| *known == name),
        };
        debug_assert!(value.is_some(), "no value for {name} in {form}");
        if let Some((_, value)) = value {
            let _ = write!(filled, "{value}");
        }
        rest = after;
    }
    filled.push_str(rest);
    filled
}

#[cfg(all(target_os = "android", not(test)))]
#[path = "language/android.rs"]
mod platform;
#[cfg(any(not(target_os = "android"), test))]
mod platform {
    pub(super) fn tell(code: &str) {
        log::debug!("the language is {code}");
    }

    pub(super) fn phone() -> String {
        super::first_told()
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeSet, fs, path::Path};

    use super::*;

    fn in_english(check: impl FnOnce()) {
        shown::set(true);
        check();
        shown::set(false);
    }

    #[test]
    fn a_phone_in_neither_language_gets_english() {
        assert_eq!(of_phone("vi"), Language::Vietnamese);
        for other in ["en", "fr", "ja", "zh", ""] {
            assert_eq!(of_phone(other), Language::English);
        }
    }

    #[test]
    fn values_are_put_into_a_text() {
        let (count, name) = (1, "{0}");
        let left = 3;
        assert_eq!(tr!("Còn {left} ngày", left), "Còn 3 ngày");
        assert_eq!(tr!("Xem {0} tin", count), "Xem 1 tin");
        in_english(|| {
            assert_eq!(tr!("Xem {0} tin", count), "See 1 message");
            assert_eq!(tr!("Xem {0} tin", 2), "See 2 messages");
            // What a value holds is not looked into.
            assert_eq!(tr!("Ảnh của {name}", name), "Picture by {0}");
            assert_eq!(tr!("không có"), "không có");
        });
    }

    #[test]
    fn what_the_server_words_is_in_english_too() {
        let told = [
            ("đã rời nhóm", "left the group"),
            ("đã thêm Lan, Minh", "added Lan, Minh"),
            ("đã đổi tên nhóm thành “Hè”", "renamed the group to “Hè”"),
            ("đã chọn Lan làm phó nhóm", "made Lan an admin"),
            ("đã xóa Lan khỏi nhóm", "removed Lan from the group"),
            ("đã bật chế độ chậm: 10 giây một tin", "turned on slow mode: one message every 10 seconds"),
            ("đã bật chế độ chậm: 1 phút một tin", "turned on slow mode: one message a minute"),
            ("đã làm một việc mới", "đã làm một việc mới"),
        ];
        let lines = [
            ("📞 Cuộc gọi thoại · 2:05", "📞 Voice call · 2:05"),
            ("🎥 Cuộc gọi video nhóm nhỡ", "🎥 Group video call, missed"),
            ("📞 Cuộc gọi thoại bị từ chối", "📞 Voice call, declined"),
            ("📷 Ảnh", "📷 Photo"),
            ("📷 Ảnh cưới", "📷 Ảnh cưới"),
            ("📞 Cuộc gọi thoại hôm qua", "📞 Cuộc gọi thoại hôm qua"),
        ];
        assert_eq!(event("đã rời nhóm"), "đã rời nhóm");
        in_english(|| {
            for (vietnamese, english) in told {
                assert_eq!(event(vietnamese), english);
            }
            for (vietnamese, english) in lines {
                assert_eq!(line(vietnamese), english);
            }
        });
    }

    fn values(text: &str) -> BTreeSet<&str> {
        text.split('{').skip(1).filter_map(|after| Some(after.split_once('}')?.0)).collect()
    }

    #[test]
    fn the_english_texts_have_the_same_values() {
        for (vietnamese, english) in english::TEXTS {
            // A singular may say "one" in words.
            for form in english.split('|') {
                assert_eq!(values(vietnamese), values(form), "{vietnamese}");
            }
            assert!(english.split('|').count() <= 2, "{vietnamese}");
        }
        assert_eq!(ENGLISH.len(), english::TEXTS.len());
    }

    /// The literals of a source, as they are written, without those of its tests.
    fn literals(source: &str) -> Vec<String> {
        let source = source.split("#[cfg(test)]\nmod tests {").next().unwrap();
        let mut found = Vec::new();
        let mut rest = source.char_indices().peekable();
        while let Some((at, letter)) = rest.next() {
            match letter {
                '/' if source[at..].starts_with("//") => while rest.next_if(|(_, c)| *c != '\n').is_some() {},
                // A letter, which may be a quote.
                '\'' if source[at..].starts_with("'\"'") || source[at..].starts_with("'\\") => {
                    rest.next();
                    rest.next();
                }
                '"' => {
                    let mut text = String::new();
                    while let Some((_, letter)) = rest.next_if(|(_, c)| *c != '"') {
                        text.push(match letter {
                            '\\' => match rest.next().unwrap().1 {
                                'n' => '\n',
                                other => other,
                            },
                            other => other,
                        });
                    }
                    rest.next();
                    found.push(text);
                }
                _ => {}
            }
        }
        found
    }

    fn sources(folder: &Path, found: &mut Vec<std::path::PathBuf>) {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                sources(&path, found);
            } else if path.extension().is_some_and(|of| of == "rs") {
                found.push(path);
            }
        }
    }

    #[test]
    fn every_text_has_an_english_one() {
        // Not for users, or not words: who builds the app reads the first two; letters
        // that measure a font. Further down, letters with their marks.
        const OTHERS: [&str; 3] = ["Chưa cấu hình Supabase", "Chép .env.example thành .env, điền URL và publishable key, rồi build lại.", "Ậg"];
        let marked = |c: char| matches!(u32::from(c), 0xc0..=0xd6 | 0xd8..=0xf6 | 0xf8..=0x1b0 | 0x1ea0..=0x1ef9);
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        sources(&src, &mut files);
        let mut missing = Vec::new();
        for file in files {
            let name = file.strip_prefix(&src).unwrap().to_string_lossy().replace('\\', "/");
            if name.starts_with("tests") || name.starts_with("language") || name == "contacts/fake.rs" {
                continue;
            }
            let source = fs::read_to_string(&file).unwrap().replace("\r\n", "\n");
            for text in literals(&source) {
                let words = text.contains(|c: char| c.is_whitespace()) || text.chars().count() < 9;
                if text.contains(marked) && words && !ENGLISH.contains_key(text.as_str()) && !OTHERS.contains(&text.as_str()) {
                    missing.push(format!("{name}: {text}"));
                }
            }
        }
        let letters = ["đ", "ìíỉĩị", "ỳýỷỹỵ"].map(|these| format!("pages/chats.rs: {these}"));
        missing.retain(|one| !letters.contains(one));
        assert!(missing.is_empty(), "add them to language/english.rs, and wrap them in tr!:\n{}", missing.join("\n"));
    }
}
