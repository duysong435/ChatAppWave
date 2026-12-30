//! Files in the buckets of `supabase/migrations`.

use nsh_core::prelude::*;
use serde::Deserialize;
use serde_json::json;

use super::http::{self, ApiError};
use crate::config;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Bucket {
    /// Files of messages, for their readers.
    Media,
    /// Pictures of people, for everybody.
    Avatars,
    /// Pictures of the store's stickers, for everybody.
    Stickers,
}

impl Bucket {
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Media => "chat-media",
            Self::Avatars => "avatars",
            Self::Stickers => "stickers",
        }
    }
}

/// How long the address of a file to open works.
const SIGNED_SECONDS: u32 = 600;

/// Adds a file. One that is there already is the same one: paths hold a new
/// id for each.
pub(crate) async fn upload(
    token: &str,
    bucket: Bucket,
    path: &str,
    mime: &str,
    bytes: Vec<u8>,
) -> Result<(), ApiError> {
    let request = HttpRequest::new("POST", http::url(&format!("/storage/v1/object/{}/{path}", bucket.id())))
        .header("Content-Type", mime)
        .body(bytes);
    match http::transfer(request, Some(token)).await {
        Err(error) if already_there(&error) => Ok(()),
        other => other.map(drop),
    }
}

/// Copies a message's file for another message, without it passing through this
/// device. A copy that is there already is the same one.
pub(crate) async fn copy(token: &str, from: &str, to: &str) -> Result<(), ApiError> {
    let body = json!({ "bucketId": Bucket::Media.id(), "sourceKey": from, "destinationKey": to });
    match http::post_text("/storage/v1/object/copy", Some(token), &body).await {
        Err(error) if already_there(&error) => Ok(()),
        other => other.map(drop),
    }
}

fn already_there(error: &ApiError) -> bool {
    matches!(error, ApiError::Refused { status, code }
        if *status == 409 || matches!(code.as_str(), "Duplicate" | "ResourceAlreadyExists" | "KeyAlreadyExists"))
}

pub(crate) async fn download(token: &str, path: &str) -> Result<Vec<u8>, ApiError> {
    let path = format!("/storage/v1/object/authenticated/{}/{path}", Bucket::Media.id());
    http::transfer(HttpRequest::new("GET", http::url(&path)), Some(token)).await
}

/// The picture of a sticker of the store.
pub(crate) async fn sticker(id: &str) -> Result<Vec<u8>, ApiError> {
    let path = format!("/storage/v1/object/public/{}/{id}", Bucket::Stickers.id());
    http::transfer(HttpRequest::new("GET", http::url(&path)), None).await
}

/// An address that saves a message's file under `name`, for minutes.
pub(crate) async fn sign(token: &str, path: &str, name: &str) -> Result<String, ApiError> {
    #[derive(Deserialize)]
    struct Signed {
        #[serde(rename = "signedURL")]
        url: String,
    }
    let path = format!("/storage/v1/object/sign/{}/{path}", Bucket::Media.id());
    let signed: Signed = http::post(&path, Some(token), &json!({ "expiresIn": SIGNED_SECONDS })).await?;
    Ok(http::url(&format!("/storage/v1{}&download={}", signed.url, encode(name))))
}

/// Deletes the user's own files; those not there are left out.
pub(crate) async fn delete(token: &str, bucket: Bucket, paths: &[String]) -> Result<(), ApiError> {
    http::change("DELETE", &format!("/storage/v1/object/{}", bucket.id()), token, &json!({ "prefixes": paths })).await
}

/// The address of a person's picture.
pub(crate) fn picture_url(path: &str) -> String {
    format!("{}/storage/v1/object/public/{}/{path}", config::base_url(), Bucket::Avatars.id())
}

/// Percent-encodes all but unreserved characters.
fn encode(text: &str) -> String {
    use std::fmt::Write;
    text.bytes().fold(String::new(), |mut encoded, byte| {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
        encoded
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_are_encoded() {
        assert_eq!(super::encode("Hồ sơ&1.pdf"), "H%E1%BB%93%20s%C6%A1%261.pdf");
    }
}
