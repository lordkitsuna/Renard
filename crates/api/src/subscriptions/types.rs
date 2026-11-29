//! Shared constants, request/response types and body parsing helpers for the
//! subscription routes.

use axum::body::Bytes;
use serde::Deserialize;
use serde::Serialize;

use crate::api_error::ApiError;

pub(crate) const INVALID_REQUEST: &str = "Invalid request sent.";
pub(crate) const SERVICE: &str = "youtube";
pub(crate) const MAX_IMPORT_IDS: usize = 10_000;
pub(crate) const MAX_UNAUTHENTICATED_IDS: usize = 500;

/// A YouTube channel id: 24 ASCII characters, alphanumeric or `_`/`-`,
/// starting with `UC`.
pub(crate) fn is_valid_channel_id(channel_id: &str) -> bool {
    let bytes = channel_id.as_bytes();
    bytes.len() == 24
        && bytes.starts_with(b"UC")
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(*byte, b'_' | b'-'))
}

/// The JSON body of /subscribe and /unsubscribe.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChannelIdBody {
    channel_id: Option<String>,
}

/// The `channelId` query of /subscribed.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SubscribedQuery {
    pub(crate) channel_id: Option<String>,
}

/// The response of /subscribed.
#[derive(Serialize)]
pub(crate) struct SubscribedResponse {
    pub(crate) subscribed: bool,
}

/// The response item of /subscriptions and /subscriptions/unauthenticated.
#[derive(Debug, PartialEq, Serialize)]
pub(crate) struct SubscriptionResponse {
    pub(crate) url: String,
    pub(crate) name: String,
    pub(crate) avatar: Option<String>,
    pub(crate) verified: bool,
}

/// The `override` query flag of /import.
#[derive(Deserialize)]
pub(crate) struct ImportQuery {
    #[serde(default)]
    pub(crate) r#override: bool,
}

/// The `channels` query of /subscriptions/unauthenticated.
#[derive(Deserialize)]
pub(crate) struct ChannelsQuery {
    pub(crate) channels: Option<String>,
}

/// The channel id of a /subscribe or /unsubscribe body; missing, blank or
/// unparsable is a 400.
pub(crate) fn channel_id_from_body(body: &Bytes) -> Result<String, ApiError> {
    let parsed: ChannelIdBody = serde_json::from_slice(body)
        .map_err(|_| ApiError::invalid_request(INVALID_REQUEST).user_facing())?;
    let channel_id = parsed
        .channel_id
        .filter(|id| !id.trim().is_empty())
        .ok_or_else(|| ApiError::invalid_request(INVALID_REQUEST).user_facing())?;
    Ok(channel_id.trim().to_string())
}

/// The channel ids of an import or unauthenticated body: a JSON array of
/// more than `max` ids is a 400, invalid ids are skipped silently.
pub(crate) fn channel_ids_from_body(body: &Bytes, max: usize) -> Result<Vec<String>, ApiError> {
    let parsed: Vec<serde_json::Value> = serde_json::from_slice(body)
        .map_err(|_| ApiError::invalid_request(INVALID_REQUEST).user_facing())?;
    if parsed.len() > max {
        return Err(ApiError::invalid_request(INVALID_REQUEST).user_facing());
    }
    let mut ids = Vec::new();
    for value in parsed {
        if let Some(id) = value.as_str() {
            let id = id.trim();
            if is_valid_channel_id(id) {
                ids.push(id.to_string());
            }
        }
    }
    Ok(ids)
}
