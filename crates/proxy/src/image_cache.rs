//! An in-memory cache for the popular proxied images (owner 12-14).
//!
//! An image is admitted on its second request within [`SEEN_FOR`], so a
//! thumbnail one viewer scrolls past once never takes memory; when the
//! configured size is full the least recently used entry goes. Entries live
//! at most [`MAX_TTL`] (less when upstream says so). Only complete `200`
//! `image/*` answers of at most [`MAX_ENTRY_BYTES`] are kept. This works
//! whether or not nginx caches in front, and it also covers the Twitch
//! images nginx's example config leaves uncached.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::Response;

/// The longest an image is kept.
pub const MAX_TTL: Duration = Duration::from_secs(60 * 60);
/// How long a first request is remembered for admission.
pub const SEEN_FOR: Duration = Duration::from_secs(60 * 60);
/// The largest image kept.
pub const MAX_ENTRY_BYTES: usize = 2 * 1024 * 1024;
/// The most first requests remembered; older ones are dropped first.
const MAX_SEEN: usize = 16_384;

/// One cached image.
struct Entry {
    body: Bytes,
    content_type: HeaderValue,
    expires: Instant,
    last_used: u64,
}

/// The cache's mutable state.
#[derive(Default)]
struct Inner {
    entries: HashMap<String, Entry>,
    seen: HashMap<String, Instant>,
    bytes: usize,
    clock: u64,
    hits: u64,
    misses: u64,
}

/// The cache's counters, for the admin overview and tests.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ImageCacheStats {
    /// Images held.
    pub entries: usize,
    /// Bytes held.
    pub bytes: usize,
    /// Requests answered from the cache.
    pub hits: u64,
    /// Requests that went upstream.
    pub misses: u64,
}

/// The popular-image cache.
pub struct ImageCache {
    inner: Mutex<Inner>,
    max_bytes: usize,
}

/// What a lookup decided.
pub enum Lookup {
    /// A cached answer.
    Hit(Response),
    /// Not cached; `admit` says whether this request's answer should be
    /// stored (the image was asked for before).
    Miss {
        /// Store the answer if it qualifies.
        admit: bool,
    },
}

impl ImageCache {
    /// A cache holding at most `max_bytes` of images.
    #[must_use]
    pub fn new(max_bytes: usize) -> Self {
        Self {
            inner: Mutex::new(Inner::default()),
            max_bytes,
        }
    }

    /// The cache for the given size in megabytes; `None` for 0 (disabled).
    #[must_use]
    pub fn with_megabytes(megabytes: usize) -> Option<Self> {
        (megabytes > 0).then(|| Self::new(megabytes.saturating_mul(1024 * 1024)))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Looks `key` (the upstream URL) up at `now`.
    pub fn lookup(&self, key: &str, now: Instant) -> Lookup {
        let mut inner = self.lock();
        inner.clock += 1;
        let clock = inner.clock;
        let fresh = match inner.entries.get_mut(key) {
            Some(entry) if entry.expires > now => {
                entry.last_used = clock;
                Some((
                    entry.body.clone(),
                    entry.content_type.clone(),
                    entry.expires.saturating_duration_since(now),
                ))
            }
            _ => None,
        };
        if let Some((body, content_type, remaining)) = fresh {
            inner.hits += 1;
            return Lookup::Hit(cached_response(body, content_type, remaining));
        }
        if let Some(stale) = inner.entries.remove(key) {
            inner.bytes -= stale.body.len();
        }
        inner.misses += 1;
        let admit = inner
            .seen
            .get(key)
            .is_some_and(|first| now.saturating_duration_since(*first) < SEEN_FOR);
        if !admit {
            if inner.seen.len() >= MAX_SEEN {
                inner
                    .seen
                    .retain(|_, first| now.saturating_duration_since(*first) < SEEN_FOR);
                if inner.seen.len() >= MAX_SEEN {
                    inner.seen.clear();
                }
            }
            inner.seen.insert(key.to_owned(), now);
        }
        Lookup::Miss { admit }
    }

    /// Whether an upstream answer qualifies for storing: a `200` image of a
    /// known size that fits, which upstream allows to be cached.
    #[must_use]
    pub fn qualifies(&self, status: StatusCode, headers: &HeaderMap) -> Option<Duration> {
        if status != StatusCode::OK {
            return None;
        }
        let image = headers
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.starts_with("image/"));
        let length = headers
            .get(header::CONTENT_LENGTH)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<usize>().ok());
        let fits = length.is_some_and(|length| length <= MAX_ENTRY_BYTES.min(self.max_bytes));
        if !image || !fits {
            return None;
        }
        ttl_of(headers)
    }

    /// Stores `body` for `key` until `now + ttl`, evicting the least
    /// recently used images to make room.
    pub fn store(
        &self,
        key: &str,
        body: Bytes,
        content_type: HeaderValue,
        ttl: Duration,
        now: Instant,
    ) {
        if body.len() > MAX_ENTRY_BYTES || body.len() > self.max_bytes {
            return;
        }
        let mut inner = self.lock();
        inner.clock += 1;
        let clock = inner.clock;
        if let Some(old) = inner.entries.remove(key) {
            inner.bytes -= old.body.len();
        }
        while inner.bytes + body.len() > self.max_bytes {
            let Some(oldest) = inner
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            if let Some(evicted) = inner.entries.remove(&oldest) {
                inner.bytes -= evicted.body.len();
            }
        }
        inner.bytes += body.len();
        inner.seen.remove(key);
        inner.entries.insert(
            key.to_owned(),
            Entry {
                body,
                content_type,
                expires: now + ttl,
                last_used: clock,
            },
        );
    }

    /// The counters.
    #[must_use]
    pub fn stats(&self) -> ImageCacheStats {
        let inner = self.lock();
        ImageCacheStats {
            entries: inner.entries.len(),
            bytes: inner.bytes,
            hits: inner.hits,
            misses: inner.misses,
        }
    }
}

/// How long upstream lets the image be kept, at most [`MAX_TTL`]; `None`
/// when it forbids caching.
fn ttl_of(headers: &HeaderMap) -> Option<Duration> {
    let Some(control) = headers
        .get(header::CACHE_CONTROL)
        .and_then(|value| value.to_str().ok())
    else {
        return Some(MAX_TTL);
    };
    let control = control.to_ascii_lowercase();
    if control.contains("no-store") || control.contains("no-cache") || control.contains("private") {
        return None;
    }
    let max_age = control
        .split(',')
        .filter_map(|part| part.trim().strip_prefix("max-age="))
        .find_map(|value| value.trim().parse::<u64>().ok());
    match max_age {
        Some(0) => None,
        Some(seconds) => Some(Duration::from_secs(seconds).min(MAX_TTL)),
        None => Some(MAX_TTL),
    }
}

/// A response for a cached image.
fn cached_response(body: Bytes, content_type: HeaderValue, remaining: Duration) -> Response {
    let mut response = Response::new(Body::from(body));
    // fix-image-cors: the same CORS headers as every other proxy answer
    // (a cache hit had none, so browser clients failed on cached images).
    *response.headers_mut() = crate::cors::cors_headers();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, content_type);
    if let Ok(value) = HeaderValue::from_str(&format!("public, max-age={}", remaining.as_secs())) {
        headers.insert(header::CACHE_CONTROL, value);
    }
    headers.insert("x-renard-cache", HeaderValue::from_static("hit"));
    response
}

/// Serves an upstream image answer, storing it in `cache` first when the
/// lookup admitted it and it qualifies; otherwise it is streamed through
/// untouched.
pub(crate) async fn serve(
    cache: Option<&ImageCache>,
    key: &str,
    admit: bool,
    upstream: reqwest::Response,
    headers: HeaderMap,
) -> Result<Response, reqwest::Error> {
    let status = upstream.status();
    let ttl = cache
        .filter(|_| admit)
        .and_then(|cache| cache.qualifies(status, &headers).map(|ttl| (cache, ttl)));
    let mut response = match ttl {
        Some((cache, ttl)) => {
            let body = upstream.bytes().await?;
            if let Some(content_type) = headers.get(header::CONTENT_TYPE) {
                cache.store(key, body.clone(), content_type.clone(), ttl, Instant::now());
            }
            Response::builder()
                .status(status)
                .body(Body::from(body))
                .expect("a built response is valid")
        }
        None => Response::builder()
            .status(status)
            .body(Body::from_stream(upstream.bytes_stream()))
            .expect("a built response is valid"),
    };
    *response.headers_mut() = crate::response_headers::response_headers(&headers, None);
    Ok(response)
}

#[cfg(test)]
#[path = "image_cache_tests.rs"]
mod tests;
