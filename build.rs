//! Compiles the Supabase URL and publishable key of `.env` (or the
//! environment) into the app, and refuses keys that must stay on a server.

use std::{env, fs, path::Path};

const NAMES: [&str; 5] =
    ["SUPABASE_URL", "SUPABASE_PUBLISHABLE_KEY", "TURN_URL", "TURN_USERNAME", "TURN_PASSWORD"];

fn main() {
    let path = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join(".env");
    println!("cargo:rerun-if-changed={}", path.display());
    let file = fs::read_to_string(&path).unwrap_or_default();
    for name in NAMES {
        println!("cargo:rerun-if-env-changed={name}");
        let value = env::var(name)
            .ok()
            .or_else(|| from_file(&file, name))
            .unwrap_or_default();
        let value = value.trim();
        assert!(
            !is_secret(value),
            "{name} holds a secret/service_role key. It would ship inside the app: \
             use the publishable (or anon) key, and rotate this one if it was shared."
        );
        println!("cargo:rustc-env={name}={value}");
    }
}

fn from_file(file: &str, name: &str) -> Option<String> {
    file.lines().find_map(|line| {
        let (key, value) = line.trim().split_once('=')?;
        (key.trim() == name).then(|| value.trim().trim_matches(['"', '\'']).to_owned())
    })
}

fn is_secret(key: &str) -> bool {
    if key.starts_with("sb_secret_") {
        return true;
    }
    // A legacy key is a JWT whose payload names its role.
    let payload = key.split('.').nth(1).unwrap_or_default();
    String::from_utf8_lossy(&decode_base64url(payload)).contains("service_role")
}

fn decode_base64url(text: &str) -> Vec<u8> {
    let (mut out, mut buffer, mut bits) = (Vec::new(), 0_u32, 0);
    for byte in text.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'-' => 62,
            b'_' => 63,
            _ => return Vec::new(),
        };
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    out
}
