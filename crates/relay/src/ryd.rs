//! Return YouTube Dislike relay client.
//!
//! GET {server}/votes?videoId={videoId} — the full video id is sent (RYD
//! has no privacy-prefix lookup). The rating is only consumed by `/streams`
//! when the extractor has no dislike count; every error, timeout, missing
//! or unparsable field is `None` and never fails the route.

use crate::config::RelayConfig;

/// Return YouTube Dislike relay client.
pub struct RydClient {
    config: RelayConfig,
    http: reqwest::Client,
}

impl RydClient {
    /// Builds a client from `config`.
    pub fn new(config: RelayConfig) -> Self {
        Self {
            config,
            http: super::http::base_client(),
        }
    }

    /// Whether the rating lookup may run at all.
    pub fn enabled(&self) -> bool {
        self.config.ryd_enabled
    }

    /// The rating of `video_id` (1-5), or `None` on any error, timeout,
    /// or missing/unparsable `rating` field.
    pub async fn rating(&self, video_id: &str) -> Option<f64> {
        let url = format!("{}/votes", self.config.ryd_url.trim_end_matches('/'));
        let request = self.http.get(&url).query(&[("videoId", video_id)]);
        let request = if self.config.ryd_timeout.is_zero() {
            request
        } else {
            request.timeout(self.config.ryd_timeout)
        };
        let response = request.send().await.ok()?;
        if !response.status().is_success() {
            return None;
        }
        let value: serde_json::Value = response.json().await.ok()?;
        value.get("rating").and_then(serde_json::Value::as_f64)
    }
}

/// The dislike count Piped derives from a like count and an RYD rating:
/// `likes * (5 - rating) / (rating - 1)`, rounded like Java `Math.round`
/// (half away from zero; the value is always non-negative here). `None`
/// when the rating is outside (1, 5] or `likes` is negative.
pub fn dislikes_from_rating(likes: i64, rating: f64) -> Option<i64> {
    if rating <= 1.0 || rating > 5.0 || likes < 0 {
        return None;
    }
    let dislikes = likes as f64 * ((5.0 - rating) / (rating - 1.0));
    Some((dislikes + 0.5).floor() as i64)
}

#[cfg(test)]
#[path = "ryd_tests.rs"]
mod tests;
