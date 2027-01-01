//! What makes the messages and files of a secret chat unreadable for everybody
//! but the two in it. Nothing here knows the app: bytes and keys go in and out.
//!
//! Each person has a *seed*, 20 random bytes, which is also their recovery code.
//! Their X25519 key pair is made of it. The key of a chat is what the two key
//! pairs agree on, mixed with the chat's id and both public keys. A message is
//! sealed with it by AES-256-GCM, bound to its chat, its own id and its sender, so
//! that the server can neither read it nor pass it off as another.

use base64::{Engine, engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD}};
use ring::{
    aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey},
    digest, hkdf,
    rand::{SecureRandom, SystemRandom},
};
use x25519_dalek::{PublicKey, StaticSecret};

/// Before every sealed message: how it was sealed.
const MARK: &str = "wave1:";
const SEED: usize = 20;
const KEY: usize = 32;
/// A message is made as long as the next multiple of this, in bytes, so that its
/// length says little of what is in it.
const STEP: usize = 256;
/// Crockford's: without the letters that look like others.
const LETTERS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/// The letters of a recovery code.
pub(crate) const CODE: usize = SEED * 8 / 5;

/// What a person's keys are made of.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Seed([u8; SEED]);

/// The public half of a person's keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Public([u8; KEY]);

/// Opens and seals what is said in one chat.
pub(crate) struct ChatKey(LessSafeKey);

/// `N` random bytes; `None`: the system gives none, so nothing may be sealed.
fn random<const N: usize>() -> Option<[u8; N]> {
    let mut bytes = [0; N];
    SystemRandom::new().fill(&mut bytes).ok()?;
    Some(bytes)
}

/// 32 bytes of `secret`, for `what` alone.
fn derive(salt: &[u8], secret: &[u8], what: &[&[u8]]) -> [u8; KEY] {
    let mut bytes = [0; KEY];
    hkdf::Salt::new(hkdf::HKDF_SHA256, salt)
        .extract(secret)
        .expand(what, hkdf::HKDF_SHA256)
        .and_then(|okm| okm.fill(&mut bytes))
        .expect("32 bytes are what one hash has");
    bytes
}

impl Seed {
    pub(crate) fn new() -> Option<Self> {
        random().map(Self)
    }

    fn secret(&self) -> StaticSecret {
        StaticSecret::from(derive(b"", &self.0, &[b"wave secret chats, identity, 1"]))
    }

    pub(crate) fn public(&self) -> Public {
        Public(PublicKey::from(&self.secret()).to_bytes())
    }

    /// As the user keeps it: groups of four letters and digits.
    pub(crate) fn code(&self) -> String {
        let mut code = String::new();
        let (mut held, mut bits) = (0_u32, 0);
        for byte in self.0 {
            held = held << 8 | u32::from(byte);
            bits += 8;
            while bits >= 5 {
                bits -= 5;
                if code.len() % 5 == 4 {
                    code.push('-');
                }
                code.push(char::from(LETTERS[(held >> bits & 31) as usize]));
            }
        }
        code
    }

    /// Reads a code however it was written down; `None`: it is none.
    pub(crate) fn from_code(code: &str) -> Option<Self> {
        let mut seed = [0; SEED];
        let (mut held, mut bits, mut letters) = (0_u32, 0, 0);
        for letter in code.chars().filter(|c| !c.is_whitespace() && *c != '-') {
            let letter = match letter.to_ascii_uppercase() {
                'O' => '0',
                'I' | 'L' => '1',
                letter => letter,
            };
            let value = LETTERS.iter().position(|l| char::from(*l) == letter)?;
            held = held << 5 | u32::try_from(value).ok()?;
            bits += 5;
            letters += 1;
            if letters > CODE {
                return None;
            }
            if bits >= 8 {
                bits -= 8;
                seed[(letters * 5 / 8) - 1] = (held >> bits & 255) as u8;
            }
        }
        (letters == CODE).then_some(Self(seed))
    }
}

impl Public {
    /// As the server keeps it.
    pub(crate) fn text(self) -> String {
        STANDARD.encode(self.0)
    }

    pub(crate) fn read(text: &str) -> Option<Self> {
        STANDARD.decode(text).ok()?.try_into().ok().map(Self)
    }
}

/// What the two compare to be sure that nobody is between them: 60 digits, the
/// same for both. As long as Signal's, for the same reason: whoever gives each
/// of them another false key must not find two that end in the same digits.
pub(crate) fn safety_code(one: Public, other: Public) -> String {
    let (first, second) = if one.0 <= other.0 { (one, other) } else { (other, one) };
    let text = [b"wave secret chats, safety code, 1".as_slice(), &first.0, &second.0].concat();
    let hash = digest::digest(&digest::SHA512, &text);
    let groups = hash.as_ref().as_chunks::<5>().0.iter().take(12).map(|part| {
        let number = part.iter().fold(0_u64, |number, byte| number << 8 | u64::from(*byte));
        format!("{:05}", number % 100_000)
    });
    groups.collect::<Vec<_>>().join(" ")
}

impl ChatKey {
    /// `None`: `theirs` is a key that would leave the chat open to everybody.
    pub(crate) fn new(mine: &Seed, theirs: Public, chat: &str) -> Option<Self> {
        let shared = mine.secret().diffie_hellman(&PublicKey::from(theirs.0));
        if !shared.was_contributory() {
            return None;
        }
        let own = mine.public();
        let (first, second) = if own.0 <= theirs.0 { (own, theirs) } else { (theirs, own) };
        let what: [&[u8]; 3] = [b"wave secret chats, messages, 1", &first.0, &second.0];
        key(&derive(chat.as_bytes(), shared.as_bytes(), &what)).map(Self)
    }

    /// `text`, a JSON value, as it goes to the server.
    pub(crate) fn seal(&self, about: &About, text: &str) -> Option<String> {
        let mut text = text.as_bytes().to_vec();
        // JSON may end in spaces.
        text.resize(text.len().next_multiple_of(STEP), b' ');
        Some(format!("{MARK}{}", URL_SAFE_NO_PAD.encode(close(&self.0, &about.bytes(), text)?)))
    }

    /// `None`: it is not from this chat, this sender and this message, or not whole.
    pub(crate) fn open(&self, about: &About, sealed: &str) -> Option<String> {
        let sealed = URL_SAFE_NO_PAD.decode(sealed.strip_prefix(MARK)?).ok()?;
        String::from_utf8(unclose(&self.0, &about.bytes(), sealed)?).ok()
    }
}

/// Which message something is the text of.
#[derive(Clone, Copy, Debug)]
pub(crate) struct About<'a> {
    pub(crate) chat: &'a str,
    pub(crate) message: &'a str,
    pub(crate) sender: &'a str,
}

impl About<'_> {
    fn bytes(&self) -> Vec<u8> {
        // No id holds a line break.
        [MARK, self.chat, self.message, self.sender].join("\n").into_bytes()
    }
}

/// A key for one file, as its message says it.
pub(crate) fn file_key() -> Option<String> {
    random::<KEY>().map(|key| STANDARD.encode(key))
}

/// The bytes of a file of message `message` as they are stored.
pub(crate) fn seal_file(of: &str, message: &str, bytes: Vec<u8>) -> Option<Vec<u8>> {
    close(&key(&STANDARD.decode(of).ok()?)?, message.as_bytes(), bytes)
}

pub(crate) fn open_file(of: &str, message: &str, bytes: Vec<u8>) -> Option<Vec<u8>> {
    unclose(&key(&STANDARD.decode(of).ok()?)?, message.as_bytes(), bytes)
}

/// How much longer something is once it is sealed.
pub(crate) const OVERHEAD: usize = NONCE_LEN + 16;

fn key(bytes: &[u8]) -> Option<LessSafeKey> {
    UnboundKey::new(&AES_256_GCM, bytes).ok().map(LessSafeKey::new)
}

/// A random nonce, then `text` sealed under it.
fn close(key: &LessSafeKey, about: &[u8], mut text: Vec<u8>) -> Option<Vec<u8>> {
    let nonce = random::<NONCE_LEN>()?;
    let tag = key.seal_in_place_separate_tag(Nonce::assume_unique_for_key(nonce), Aad::from(about), &mut text).ok()?;
    let mut sealed = Vec::with_capacity(text.len() + OVERHEAD);
    sealed.extend_from_slice(&nonce);
    sealed.extend_from_slice(&text);
    sealed.extend_from_slice(tag.as_ref());
    Some(sealed)
}

fn unclose(key: &LessSafeKey, about: &[u8], mut sealed: Vec<u8>) -> Option<Vec<u8>> {
    let nonce = sealed.get(..NONCE_LEN)?.try_into().ok()?;
    let length = key
        .open_within(Nonce::assume_unique_for_key(nonce), Aad::from(about), &mut sealed, NONCE_LEN..)
        .ok()?
        .len();
    sealed.truncate(length);
    Some(sealed)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ABOUT: About = About { chat: "c1", message: "m1", sender: "me" };

    fn pair() -> (Seed, Seed) {
        (Seed([1; SEED]), Seed([2; SEED]))
    }

    fn hex(text: &str) -> Vec<u8> {
        (0..text.len()).step_by(2).map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap()).collect()
    }

    #[test]
    fn keys_agree_as_rfc_7748_says() {
        let secret = |text: &str| StaticSecret::from(<[u8; 32]>::try_from(hex(text)).unwrap());
        let alice = secret("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a");
        let bob = secret("5dab087e624a8a4b79e17f8b83800ee66f3bb1292618b6fd1c2f8b27ff88e0eb");
        let shared = hex("4a5d9d5ba4ce2de1728e3bf480350f25e07e21c947d19e3376f09b3c1e161742");
        assert_eq!(alice.diffie_hellman(&PublicKey::from(&bob)).as_bytes().as_slice(), shared);
        assert_eq!(bob.diffie_hellman(&PublicKey::from(&alice)).as_bytes().as_slice(), shared);
    }

    #[test]
    fn the_other_one_reads_it_and_nobody_else() {
        let (mine, theirs) = pair();
        let here = ChatKey::new(&mine, theirs.public(), "c1").unwrap();
        let there = ChatKey::new(&theirs, mine.public(), "c1").unwrap();
        let sealed = here.seal(&ABOUT, r#"{"body":"Hẹn 8 giờ"}"#).unwrap();
        assert!(!sealed.contains("giờ") && sealed.starts_with(MARK));
        assert_eq!(there.open(&ABOUT, &sealed).unwrap().trim_end(), r#"{"body":"Hẹn 8 giờ"}"#);
        let third = ChatKey::new(&Seed([3; SEED]), mine.public(), "c1").unwrap();
        assert_eq!(third.open(&ABOUT, &sealed), None);
        let elsewhere = ChatKey::new(&theirs, mine.public(), "c2").unwrap();
        assert_eq!(elsewhere.open(&ABOUT, &sealed), None, "each chat has a key of its own");
    }

    #[test]
    fn the_server_cannot_change_or_move_a_message() {
        let (mine, theirs) = pair();
        let key = ChatKey::new(&mine, theirs.public(), "c1").unwrap();
        let sealed = key.seal(&ABOUT, "{}").unwrap();
        for about in [About { chat: "c2", ..ABOUT }, About { message: "m2", ..ABOUT }, About { sender: "u2", ..ABOUT }] {
            assert_eq!(key.open(&about, &sealed), None, "{about:?}");
        }
        for at in [MARK.len(), sealed.len() / 2, sealed.len() - 2] {
            let mut bytes = sealed.clone().into_bytes();
            bytes[at] = if bytes[at] == b'A' { b'B' } else { b'A' };
            assert_eq!(key.open(&ABOUT, &String::from_utf8(bytes).unwrap()), None, "changed at {at}");
        }
        assert_eq!(key.open(&ABOUT, "Xin chào"), None, "words in the open are not from the other one");
        assert_eq!(key.open(&ABOUT, MARK), None);
    }

    #[test]
    fn a_length_says_little_and_the_same_words_look_different() {
        let (mine, theirs) = pair();
        let key = ChatKey::new(&mine, theirs.public(), "c1").unwrap();
        let (short, long) = (key.seal(&ABOUT, "1").unwrap(), key.seal(&ABOUT, &"1".repeat(200)).unwrap());
        assert_eq!(short.len(), long.len());
        assert_ne!(key.seal(&ABOUT, "1"), key.seal(&ABOUT, "1"));
    }

    #[test]
    fn a_code_is_read_however_it_was_written_down() {
        let seed = Seed::new().unwrap();
        let code = seed.code();
        assert_eq!(code.len(), CODE + CODE / 4 - 1, "{code}");
        assert!(Seed::from_code(&code) == Some(seed.clone()));
        assert!(Seed::from_code(&code.to_lowercase().replace('-', " ")) == Some(seed.clone()));
        assert!(Seed::from_code(&code.replace('0', "o").replace('1', "l")) == Some(seed));
        for wrong in ["", "ABCD", &code[1..], &format!("{code}0"), &code.replacen(|_| true, "U", 1)] {
            assert!(Seed::from_code(wrong).is_none(), "{wrong}");
        }
    }

    #[test]
    fn a_code_always_makes_the_same_keys() {
        // A later version must read what this one sealed.
        let seed = Seed([7; SEED]);
        assert_eq!(seed.code(), "0W3G-E1R7-0W3G-E1R7-0W3G-E1R7-0W3G-E1R7");
        assert_eq!(seed.public().text(), "cIHmvmD/5vonV4zmsk1pcIYsC0VZ2IZ0nOmT52cpPyk=");
        assert_eq!(Public::read(&seed.public().text()), Some(seed.public()));
    }

    #[test]
    fn what_another_program_sealed_opens() {
        // Made with Node's cryptography, from what the top of this file says.
        let (mine, theirs) = pair();
        let key = ChatKey::new(&theirs, mine.public(), "c1").unwrap();
        let sealed = "wave1:CQkJCQkJCQkJCQkJE3YW2h7vckmAy4mtDls4m72GypmhybN0dCp2_5oZDilLXzfdKmhufA";
        assert_eq!(key.open(&ABOUT, sealed).as_deref(), Some(r#"{"body":"Hẹn 8 giờ"}"#));
        assert_eq!(
            safety_code(mine.public(), theirs.public()),
            "87925 45386 97714 94918 84359 53510 60413 76970 11463 30509 44961 29343"
        );
    }

    #[test]
    fn both_see_the_same_safety_code() {
        let (mine, theirs) = pair();
        let code = safety_code(mine.public(), theirs.public());
        assert_eq!(code, safety_code(theirs.public(), mine.public()));
        assert_eq!(code.split(' ').map(str::len).collect::<Vec<_>>(), [5; 12]);
        assert_ne!(code, safety_code(mine.public(), Seed([3; SEED]).public()));
    }

    #[test]
    fn a_key_that_would_open_the_chat_to_all_is_refused() {
        assert!(ChatKey::new(&Seed([1; SEED]), Public([0; KEY]), "c1").is_none());
    }

    #[test]
    fn a_file_opens_with_its_own_key_for_its_own_message() {
        let (key, other) = (file_key().unwrap(), file_key().unwrap());
        let bytes = vec![9; 5000];
        let sealed = seal_file(&key, "m1", bytes.clone()).unwrap();
        assert_eq!(sealed.len(), bytes.len() + OVERHEAD);
        assert_eq!(open_file(&key, "m1", sealed.clone()), Some(bytes));
        assert_eq!(open_file(&key, "m2", sealed.clone()), None);
        assert_eq!(open_file(&other, "m1", sealed), None);
        assert_eq!(open_file("?", "m1", vec![0; 99]), None);
    }
}
