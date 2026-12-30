//! DeArrow relay client (privacy-preserving hash-prefix lookup).
//!
//! GET {server}/api/branding/{hash4} returns an object keyed by video id;
//! non-original thumbnails are rewritten through the caller's
//! `rewrite_image_url` (the relay crate must not depend on the proxy crate;
//! 3.11b passes the proxy helper).

use futures_util::future::join_all;
use moka::future::Cache;
use serde_json::{Map, Value};

use crate::alea::alea;
use crate::config::RelayConfig;
use crate::hash::hash_prefix;

/// DeArrow relay client with a per-video-id moka cache.
pub struct DeArrowClient {
    config: RelayConfig,
    http: reqwest::Client,
    cache: Cache<String, Value>,
}

impl DeArrowClient {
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

    /// DeArrow objects keyed by video id; ids whose every server failed map
    /// to `null`. Errors are never cached.
    pub async fn dearrow<F: Fn(&str) -> String>(
        &self,
        video_ids: &[String],
        rewrite_image_url: F,
    ) -> Map<String, Value> {
        let values = join_all(
            video_ids
                .iter()
                .map(|video_id| self.fetch_one(video_id, &rewrite_image_url)),
        )
        .await;
        let mut result: Map<String, Value> = Map::new();
        for (video_id, value) in video_ids.iter().zip(values) {
            result.insert(video_id.clone(), value);
        }
        result
    }

    async fn fetch_one<F: Fn(&str) -> String>(
        &self,
        video_id: &str,
        rewrite_image_url: &F,
    ) -> Value {
        // Concurrent misses for one id share a single upstream fetch; a
        // `null` (every server failed) is never cached.
        let init = async {
            let value = self.fetch(video_id, rewrite_image_url).await;
            (!value.is_null()).then_some(value)
        };
        self.cache
            .optionally_get_with_by_ref(video_id, init)
            .await
            .unwrap_or(Value::Null)
    }

    /// Tries each server in order; a 200 that lacks the id is a miss, not an
    /// error. All servers failing means `null`.
    async fn fetch<F: Fn(&str) -> String>(&self, video_id: &str, rewrite_image_url: &F) -> Value {
        let prefix = hash_prefix(video_id);
        for server in &self.config.sponsorblock_servers {
            let url = format!("{server}/api/branding/{prefix}");
            let Ok(response) = self.http.get(&url).send().await else {
                continue;
            };
            if !response.status().is_success() {
                continue;
            }
            let Some(body) = super::http::json_body(response).await else {
                continue;
            };
            return match body.get(video_id) {
                Some(object) => rewrite_thumbnails(object, video_id, rewrite_image_url),
                None => default_object(video_id),
            };
        }
        Value::Null
    }
}

/// Sets "thumbnail" on every non-original entry to the proxied DeArrow
/// thumbnail URL.
fn rewrite_thumbnails<F: Fn(&str) -> String>(
    object: &Value,
    video_id: &str,
    rewrite_image_url: &F,
) -> Value {
    let mut result = object.clone();
    let Some(thumbnails) = result.get_mut("thumbnails").and_then(Value::as_array_mut) else {
        return result;
    };
    for thumbnail in thumbnails {
        let is_original = thumbnail.get("original").and_then(Value::as_bool);
        if is_original.unwrap_or(true) {
            continue;
        }
        let Some(timestamp) = thumbnail.get("timestamp").and_then(Value::as_number) else {
            continue;
        };
        let url = format!(
            "https://dearrow-thumb.ajay.app/api/v1/getThumbnail?videoID={video_id}&time={timestamp}"
        );
        thumbnail["thumbnail"] = Value::String(rewrite_image_url(&url));
    }
    result
}

/// Default shape when a server answered but has no entry for the id
/// (LibreTube's DeArrowContent needs all four keys).
fn default_object(video_id: &str) -> Value {
    let mut object = Map::new();
    object.insert("titles".to_string(), Value::Array(vec![]));
    object.insert("thumbnails".to_string(), Value::Array(vec![]));
    object.insert("videoDuration".to_string(), Value::Null);
    object.insert("randomTime".to_string(), Value::from(alea(video_id)));
    Value::Object(object)
}

#[cfg(test)]
mod tests {
    use super::{default_object, rewrite_thumbnails};
    use serde_json::Value;
    use serde_json::json;

    fn passthrough(url: &str) -> String {
        format!("PROXIED:{url}")
    }

    #[test]
    fn rewrites_only_non_original_thumbnails() {
        let object = json!({
            "thumbnails": [
                {"thumbnail": "a", "original": true},
                {"thumbnail": "b", "original": false, "timestamp": 12.5},
            ]
        });
        let result = rewrite_thumbnails(&object, "dQw4w9WgXcQ", &passthrough);
        let thumbnails = result
            .get("thumbnails")
            .and_then(Value::as_array)
            .expect("thumbnails array present");
        assert_eq!(
            thumbnails[0].get("thumbnail").and_then(Value::as_str),
            Some("a"),
            "original thumbnails are untouched"
        );
        assert_eq!(
            thumbnails[1].get("thumbnail").and_then(Value::as_str),
            Some(
                "PROXIED:https://dearrow-thumb.ajay.app/api/v1/getThumbnail?videoID=dQw4w9WgXcQ&time=12.5"
            ),
            "non-original thumbnails use the proxied DeArrow URL"
        );
    }

    #[test]
    fn missing_timestamp_is_left_alone() {
        let object = json!({"thumbnails": [{"thumbnail": "b", "original": false}]});
        let result = rewrite_thumbnails(&object, "dQw4w9WgXcQ", &passthrough);
        assert_eq!(
            result.get("thumbnails").unwrap()[0]
                .get("thumbnail")
                .and_then(Value::as_str),
            Some("b"),
            "no timestamp means no rewrite"
        );
    }

    #[test]
    fn default_object_shape() {
        let result = default_object("dQw4w9WgXcQ");
        assert_eq!(
            result.get("titles"),
            Some(&json!([])),
            "titles is an empty array"
        );
        assert_eq!(
            result.get("thumbnails"),
            Some(&json!([])),
            "thumbnails is an empty array"
        );
        assert_eq!(
            result.get("videoDuration"),
            Some(&Value::Null),
            "videoDuration is null"
        );
        let random_time = result.get("randomTime").and_then(Value::as_f64);
        assert!(
            random_time.is_some_and(|t| (0.0..1.0).contains(&t)),
            "randomTime {random_time:?} is in [0, 1)"
        );
    }
}
