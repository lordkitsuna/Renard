//! SponsorBlock relay client (privacy-preserving hash-prefix lookup).
//!
//! GET {server}/api/skipSegments/{hash4}?categories=... — the video id
//! itself is never sent. Servers are tried in order; the matching element
//! is passed through as raw JSON.

use std::sync::Arc;

use moka::future::Cache;
use serde_json::Value;
use url::form_urlencoded;

use crate::config::RelayConfig;
use crate::error::RelayError;
use crate::hash::hash_prefix;

/// SponsorBlock relay client with a moka cache (key: id + categories + types).
pub struct SponsorBlockClient {
    config: RelayConfig,
    http: reqwest::Client,
    cache: Cache<SponsorKey, Value>,
}

/// Cache key: video id + categories + action types.
#[derive(Clone, PartialEq, Eq, Hash)]
struct SponsorKey {
    video_id: String,
    categories: Vec<String>,
    action_types: Vec<String>,
}

impl SponsorBlockClient {
    /// Builds a client from `config`; the cache TTL and capacity come from it.
    pub fn new(config: RelayConfig) -> Self {
        let cache = Cache::builder()
            .max_capacity(config.max_entries)
            .time_to_live(config.cache_ttl)
            .build();
        Self {
            config,
            http: super::http::base_client(),
            cache,
        }
    }

    /// Skip segments for `video_id`, as raw JSON (LibreTube reads its
    /// fields untouched); `{}` when the server has no entry.
    pub async fn sponsors(
        &self,
        video_id: &str,
        categories: &[String],
        action_types: Option<&[String]>,
    ) -> Result<Value, RelayError> {
        let key = SponsorKey {
            video_id: video_id.to_string(),
            categories: categories.to_vec(),
            action_types: action_types.map(<[String]>::to_vec).unwrap_or_default(),
        };
        // Concurrent misses for one key share a single upstream fetch; an
        // error is handed to every waiter and never cached.
        self.cache
            .try_get_with(key, self.fetch(video_id, categories, action_types))
            .await
            .map_err(Arc::unwrap_or_clone)
    }

    /// Tries each server in order; all failing means [`RelayError::AllServersDown`].
    async fn fetch(
        &self,
        video_id: &str,
        categories: &[String],
        action_types: Option<&[String]>,
    ) -> Result<Value, RelayError> {
        let prefix = hash_prefix(video_id);
        let categories = encoded_json(categories);
        for server in &self.config.sponsorblock_servers {
            let mut url = format!("{server}/api/skipSegments/{prefix}?categories={categories}");
            if let Some(action_types) = action_types {
                url = format!("{url}&actionTypes={}", encoded_json(action_types));
            }
            let Ok(response) = self.http.get(&url).send().await else {
                continue;
            };
            if !response.status().is_success() {
                continue;
            }
            let Some(body) = super::http::json_body(response).await else {
                return Err(RelayError::InvalidJson);
            };
            let Some(segments) = body.as_array() else {
                return Err(RelayError::InvalidJson);
            };
            return Ok(
                pick_segment(segments, video_id).unwrap_or(Value::Object(serde_json::Map::new()))
            );
        }
        Err(RelayError::AllServersDown)
    }
}

/// The element whose "videoID" equals `video_id` (case-insensitive).
pub(crate) fn pick_segment(segments: &[Value], video_id: &str) -> Option<Value> {
    segments
        .iter()
        .find(|segment| {
            segment
                .get("videoID")
                .and_then(Value::as_str)
                .is_some_and(|id| id.eq_ignore_ascii_case(video_id))
        })
        .cloned()
}

/// JSON list as a URL-encoded query value (Piped URLEncoder.encode).
fn encoded_json(list: &[String]) -> String {
    let json = serde_json::to_string(list).expect("a list of strings always serializes");
    form_urlencoded::byte_serialize(json.as_bytes()).collect()
}

#[cfg(test)]
mod tests {
    use super::pick_segment;
    use serde_json::json;

    #[test]
    fn picks_matching_video_id_case_insensitive() {
        let segments = vec![
            json!({"videoID": "abc"}),
            json!({"videoID": "dQw4w9WgXcQ", "segment": [1.0, 2.0]}),
        ];
        let picked = pick_segment(&segments, "DQW4W9WGXCQ").expect("a matching segment is found");
        assert_eq!(
            picked,
            json!({"videoID": "dQw4w9WgXcQ", "segment": [1.0, 2.0]}),
            "the matching segment is returned"
        );
    }

    #[test]
    fn no_match_gives_none() {
        let segments = vec![json!({"videoID": "abc"})];
        assert!(
            pick_segment(&segments, "dQw4w9WgXcQ").is_none(),
            "no matching videoID means None (client returns an empty object)"
        );
    }

    #[test]
    fn empty_segments_give_none() {
        assert!(
            pick_segment(&[], "dQw4w9WgXcQ").is_none(),
            "an empty list means None"
        );
    }
}
