//! Phone numbers: the user's own, and who gave one.

use serde::Deserialize;
use serde_json::json;

use super::{
    db::Profile,
    http::{self, ApiError},
};

/// How many numbers the server takes at once.
const BATCH: usize = 500;

/// Somebody who says that this number is theirs.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct Match {
    pub(crate) phone: String,
    #[serde(flatten)]
    pub(crate) profile: Profile,
}

pub(crate) async fn mine(token: &str) -> Result<Option<String>, ApiError> {
    http::post("/rest/v1/rpc/my_phone", Some(token), &json!({})).await
}

/// `None` takes the number away.
pub(crate) async fn set(token: &str, phone: Option<&str>) -> Result<(), ApiError> {
    http::post_text("/rest/v1/rpc/set_phone", Some(token), &json!({ "p_phone": phone })).await.map(drop)
}

pub(crate) async fn find(token: &str, phones: &[String]) -> Result<Vec<Match>, ApiError> {
    let mut found = Vec::new();
    for batch in phones.chunks(BATCH) {
        let some: Vec<Match> =
            http::post("/rest/v1/rpc/find_by_phone", Some(token), &json!({ "p_phones": batch })).await?;
        found.extend(some);
    }
    Ok(found)
}
