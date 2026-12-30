//! People nearby: who looked around in the last hour, as the user did.

use serde::Deserialize;
use serde_json::json;

use super::{
    db::Profile,
    http::{self, ApiError},
};

/// Somebody within this many kilometers, or about so far away.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct Near {
    pub(crate) km: u32,
    #[serde(flatten)]
    pub(crate) profile: Profile,
}

/// Seconds until others no longer see the user; `None` while they do not.
pub(crate) async fn left(token: &str) -> Result<Option<u32>, ApiError> {
    http::post("/rest/v1/rpc/nearby_left", Some(token), &json!({})).await
}

/// Who is around where the user last looked from.
pub(crate) async fn people(token: &str) -> Result<Vec<Near>, ApiError> {
    http::post("/rest/v1/rpc/people_nearby", Some(token), &json!({})).await
}

/// Shows the user around this place for an hour, and tells who is there.
pub(crate) async fn look(token: &str, lat: f64, lon: f64) -> Result<Vec<Near>, ApiError> {
    http::post("/rest/v1/rpc/look_around", Some(token), &json!({ "p_lat": lat, "p_lon": lon })).await
}

/// Hides the user again, and makes the server forget where they were.
pub(crate) async fn leave(token: &str) -> Result<(), ApiError> {
    http::post_text("/rest/v1/rpc/leave_nearby", Some(token), &json!({})).await.map(drop)
}
