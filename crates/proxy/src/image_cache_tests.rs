use std::time::{Duration, Instant};

use axum::body::Bytes;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};

use super::{ImageCache, Lookup, MAX_ENTRY_BYTES, MAX_TTL, SEEN_FOR, ttl_of};

fn admit(cache: &ImageCache, key: &str, now: Instant) -> Option<bool> {
    match cache.lookup(key, now) {
        Lookup::Hit(_) => None,
        Lookup::Miss { admit } => Some(admit),
    }
}

fn jpeg() -> HeaderValue {
    HeaderValue::from_static("image/jpeg")
}

fn image_headers(length: usize, cache_control: Option<&str>) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, jpeg());
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(length));
    if let Some(value) = cache_control {
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_str(value).unwrap());
    }
    headers
}

#[test]
fn an_image_is_admitted_on_its_second_request_within_the_window() {
    let cache = ImageCache::new(1024);
    let now = Instant::now();
    assert_eq!(admit(&cache, "a", now), Some(false));
    assert_eq!(admit(&cache, "a", now + Duration::from_secs(5)), Some(true));
    // A first request older than the window does not count.
    assert_eq!(admit(&cache, "b", now), Some(false));
    assert_eq!(
        admit(&cache, "b", now + SEEN_FOR + Duration::from_secs(1)),
        Some(false)
    );
}

#[test]
fn a_stored_image_is_served_until_it_expires() {
    let cache = ImageCache::new(1024);
    let now = Instant::now();
    cache.store(
        "a",
        Bytes::from_static(b"abc"),
        jpeg(),
        Duration::from_secs(60),
        now,
    );
    let Lookup::Hit(response) = cache.lookup("a", now + Duration::from_secs(10)) else {
        panic!("expected a hit");
    };
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "image/jpeg");
    assert_eq!(
        response.headers()[header::CACHE_CONTROL],
        "public, max-age=50"
    );
    assert_eq!(response.headers()["x-renard-cache"], "hit");
    // fix-image-cors: a hit carries the proxy's CORS headers too.
    assert_eq!(response.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], "*");
    assert!(admit(&cache, "a", now + Duration::from_secs(61)).is_some());
    let stats = cache.stats();
    assert_eq!(
        (stats.entries, stats.bytes, stats.hits, stats.misses),
        (0, 0, 1, 1)
    );
}

#[test]
fn the_least_recently_used_image_is_evicted_when_full() {
    let cache = ImageCache::new(10);
    let now = Instant::now();
    let ttl = Duration::from_secs(60);
    cache.store("a", Bytes::from_static(b"aaaa"), jpeg(), ttl, now);
    cache.store("b", Bytes::from_static(b"bbbb"), jpeg(), ttl, now);
    // Using "a" makes "b" the least recently used.
    assert!(admit(&cache, "a", now).is_none());
    cache.store("c", Bytes::from_static(b"cccc"), jpeg(), ttl, now);
    assert!(admit(&cache, "a", now).is_none());
    assert!(admit(&cache, "c", now).is_none());
    assert!(admit(&cache, "b", now).is_some());
    assert_eq!(cache.stats().bytes, 8);
}

#[test]
fn images_too_large_are_not_stored() {
    let cache = ImageCache::new(4);
    let now = Instant::now();
    cache.store("a", Bytes::from_static(b"aaaaa"), jpeg(), MAX_TTL, now);
    assert_eq!(cache.stats().entries, 0);
    let big = ImageCache::new(MAX_ENTRY_BYTES * 4);
    assert!(
        big.qualifies(StatusCode::OK, &image_headers(MAX_ENTRY_BYTES, None))
            .is_some()
    );
    assert!(
        big.qualifies(StatusCode::OK, &image_headers(MAX_ENTRY_BYTES + 1, None))
            .is_none()
    );
}

#[test]
fn only_cacheable_successful_images_of_known_size_qualify() {
    let cache = ImageCache::new(1024);
    assert_eq!(
        cache.qualifies(StatusCode::OK, &image_headers(10, None)),
        Some(MAX_TTL)
    );
    assert!(
        cache
            .qualifies(StatusCode::NOT_FOUND, &image_headers(10, None))
            .is_none()
    );
    assert!(
        cache
            .qualifies(StatusCode::PARTIAL_CONTENT, &image_headers(10, None))
            .is_none()
    );
    let mut text = image_headers(10, None);
    text.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/html"));
    assert!(cache.qualifies(StatusCode::OK, &text).is_none());
    let mut unknown_size = image_headers(10, None);
    unknown_size.remove(header::CONTENT_LENGTH);
    assert!(cache.qualifies(StatusCode::OK, &unknown_size).is_none());
}

#[test]
fn upstream_cache_control_limits_the_lifetime() {
    let headers = |value: &str| image_headers(1, Some(value));
    assert_eq!(
        ttl_of(&headers("public, max-age=120")),
        Some(Duration::from_secs(120))
    );
    assert_eq!(ttl_of(&headers("max-age=86400")), Some(MAX_TTL));
    assert_eq!(ttl_of(&headers("max-age=0")), None);
    assert_eq!(ttl_of(&headers("no-store")), None);
    assert_eq!(ttl_of(&headers("private, max-age=60")), None);
    assert_eq!(ttl_of(&image_headers(1, None)), Some(MAX_TTL));
}

#[test]
fn zero_megabytes_disables_the_cache() {
    assert!(ImageCache::with_megabytes(0).is_none());
    assert!(ImageCache::with_megabytes(1).is_some());
}
