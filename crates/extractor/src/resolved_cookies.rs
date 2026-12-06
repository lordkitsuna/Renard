//! In-memory cache of resolved login cookies (yt-auth-4). With botguard,
//! rustypipe needs a signed-in cookie's session headers (its datasync id
//! is the PO-token identity), which costs one youtube.com page fetch to
//! resolve. Keyed by the EXACT cookie string (no hash, so two users can
//! never collide), kept for [`RESOLVED_TTL`], at most
//! [`MAX_RESOLVED`] entries; never persisted.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long a resolution is reused.
pub(crate) const RESOLVED_TTL: Duration = Duration::from_secs(60 * 60);

/// The most cookies kept at once.
pub(crate) const MAX_RESOLVED: usize = 256;

/// Resolved values `V` by cookie string.
pub(crate) struct ResolvedCookies<V> {
    entries: Mutex<HashMap<String, (Instant, V)>>,
}

impl<V: Clone> ResolvedCookies<V> {
    pub(crate) fn new() -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
        }
    }

    /// The live resolution of `cookie` at `now`.
    pub(crate) fn get(&self, cookie: &str, now: Instant) -> Option<V> {
        // Poisoned: a panic mid-update; resolve again rather than trust it.
        let entries = self.entries.lock().ok()?;
        entries
            .get(cookie)
            .filter(|(at, _)| now.duration_since(*at) < RESOLVED_TTL)
            .map(|(_, value)| value.clone())
    }

    /// Stores the resolution of `cookie` made at `now`, dropping expired
    /// entries and, at the cap, the oldest one.
    pub(crate) fn put(&self, cookie: &str, value: V, now: Instant) {
        let Ok(mut entries) = self.entries.lock() else {
            return;
        };
        entries.retain(|_, (at, _)| now.duration_since(*at) < RESOLVED_TTL);
        if entries.len() >= MAX_RESOLVED
            && let Some(oldest) = entries
                .iter()
                .min_by_key(|(_, (at, _))| *at)
                .map(|(key, _)| key.clone())
        {
            entries.remove(&oldest);
        }
        entries.insert(cookie.to_owned(), (now, value));
    }
}

#[cfg(test)]
#[path = "resolved_cookies_tests.rs"]
mod tests;
