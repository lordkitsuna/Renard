//! The shared outgoing HTTP client for the relay servers and the RSS feeds.
//!
//! Without timeouts a hanging server would hold a task forever; the
//! redirect policy follows at most five hops and never off `https`, so a
//! relay server cannot redirect the client to an attacker.

use reqwest::redirect::Policy;

/// The maximum number of redirects the client follows.
const MAX_REDIRECTS: usize = 5;

/// Timeout for establishing a connection.
const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// Timeout between consecutive reads of a response body.
const READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// A client with connect and read timeouts and a bounded, `https`-only
/// redirect policy.
///
/// # Panics
///
/// Only if the static builder configuration is invalid; it is always
/// valid, so this never happens in practice.
pub fn base_client() -> reqwest::Client {
    let policy = Policy::custom(|attempt| {
        let too_many = attempt.previous().len() > MAX_REDIRECTS;
        if too_many || attempt.url().scheme() != "https" {
            attempt.stop()
        } else {
            attempt.follow()
        }
    });
    reqwest::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(READ_TIMEOUT)
        .redirect(policy)
        .build()
        .expect("the client builder is valid")
}
