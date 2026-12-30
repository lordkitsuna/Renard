//! `Cache-Control` headers for the public API routes.
//!
//! Values were verified against Piped-Backend (sub-step 3.7d1). The header is
//! added only on 2xx responses. `/healthcheck` and `/proxy` live on the
//! server router and never pass through this middleware, so they are left
//! untouched.

use axum::extract::Request;
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::Response;

/// The `Cache-Control` value for a public route path, if any.
pub(crate) fn cache_control_for(path: &str) -> Option<&'static str> {
    const TENS_OF_MINUTES: &str = "public, max-age=600";
    const HOUR: &str = "public, max-age=3600";

    Some(match path {
        "/config" => "public, max-age=86400",
        p if p.starts_with("/streams/") => "public, s-maxage=21540, max-age=30",
        p if p.starts_with("/channel/") || p.starts_with("/user/") || p.starts_with("/@/") => {
            TENS_OF_MINUTES
        }
        p if p.starts_with("/nextpage/channel/") || p == "/channels/tabs" => HOUR,
        p if p.starts_with("/playlists/") => TENS_OF_MINUTES,
        p if p.starts_with("/nextpage/playlists/") => HOUR,
        p if p == "/search" || p == "/suggestions" => TENS_OF_MINUTES,
        p if p.starts_with("/nextpage/search") => HOUR,
        p if p.starts_with("/comments/") => "public, max-age=1200",
        p if p.starts_with("/nextpage/comments/") => HOUR,
        p if p.starts_with("/sponsors/") || p == "/dearrow" => HOUR,
        "/trending" => HOUR,
        // A clip always points at the same video.
        p if p.starts_with("/clips/") => "public, max-age=31536000, immutable",
        _ => return None,
    })
}

/// What an extended route answers unless it says otherwise: most `/x/`
/// answers belong to one user, so no cache may keep them (G4).
const PER_USER: &str = "private, no-store";

/// The `/x/` routes whose answers are the same for everyone; they send no
/// `Cache-Control` of their own.
const SHARED_EXTENDED: [&str; 3] = ["/x/openapi.json", "/x/streams/", "/x/channels/"];

/// The Piped routes whose answers belong to one user (their handlers set
/// `private, no-store` themselves too; this keeps a missed one safe).
/// `/user/delete` shares its prefix with the public `/user/{name}`.
const PER_USER_PIPED: [&str; 12] = [
    "/feed",
    "/feed/rss",
    "/subscriptions",
    "/subscribed",
    "/subscribe",
    "/unsubscribe",
    "/import",
    "/import/playlist",
    "/register",
    "/login",
    "/logout",
    "/user/delete",
];

/// Whether `path` is a route that may answer per-user data: the user's
/// playlists, which share their prefix with the public `/user/{name}`, and
/// the extended routes. A new `/x/` route counts as one until it is listed
/// as shared.
fn is_per_user(path: &str) -> bool {
    PER_USER_PIPED.contains(&path)
        || path == "/user/playlists"
        || path.starts_with("/user/playlists/")
        || path.starts_with("/x/")
            && !SHARED_EXTENDED
                .iter()
                .any(|shared| path.starts_with(shared))
}

/// Middleware that adds the `Cache-Control` header on 2xx responses to the
/// public API routes, and `private, no-store` to every answer that may be
/// per-user (see [`is_per_user`]) and sets no `Cache-Control` itself.
pub(crate) async fn cache_control(request: Request, next: Next) -> Result<Response, StatusCode> {
    let path = request.uri().path().to_owned();
    let mut response = next.run(request).await;
    if is_per_user(&path) && !response.headers().contains_key(header::CACHE_CONTROL) {
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static(PER_USER));
    }
    // `/channel/{id}` answers JSON or, to an HTML Accept, a redirect to
    // the web page: a cache must key on Accept.
    if path.starts_with("/channel/") {
        response
            .headers_mut()
            .append(header::VARY, HeaderValue::from_static("Accept"));
    }
    let Some(value) = cache_control_for(&path) else {
        return Ok(response);
    };
    // A handler that chose its own (a private, per-viewer answer) keeps it.
    if response.status().is_success() && !response.headers().contains_key(header::CACHE_CONTROL) {
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static(value));
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::{cache_control_for, is_per_user};

    #[test]
    fn exact_paths_get_their_values() {
        assert_eq!(
            cache_control_for("/config").expect("config is a public route"),
            "public, max-age=86400"
        );
        for path in [
            "/channels/tabs",
            "/search",
            "/suggestions",
            "/trending",
            "/dearrow",
        ] {
            let expected = if path == "/search" || path == "/suggestions" {
                "public, max-age=600"
            } else {
                "public, max-age=3600"
            };
            assert_eq!(cache_control_for(path), Some(expected), "{path}");
        }
    }

    #[test]
    fn parameterized_paths_get_their_values() {
        let cases = [
            ("/streams/dQw4w9WgXcQ", "public, s-maxage=21540, max-age=30"),
            ("/channel/UCXuqSBlHAE6Xw-yeJA0Tunw", "public, max-age=600"),
            ("/user/SomeName", "public, max-age=600"),
            ("/@/SomeHandle", "public, max-age=600"),
            ("/playlists/PLabcdef", "public, max-age=600"),
            ("/comments/dQw4w9WgXcQ", "public, max-age=1200"),
            ("/sponsors/dQw4w9WgXcQ", "public, max-age=3600"),
            (
                "/nextpage/channel/UCXuqSBlHAE6Xw-yeJA0Tunw",
                "public, max-age=3600",
            ),
            ("/nextpage/playlists/PLabcdef", "public, max-age=3600"),
            ("/nextpage/comments/dQw4w9WgXcQ", "public, max-age=3600"),
            ("/nextpage/search", "public, max-age=3600"),
        ];
        for (path, expected) in cases {
            assert_eq!(cache_control_for(path), Some(expected), "{path}");
        }
    }

    #[test]
    fn non_public_paths_get_no_value() {
        for path in [
            "/healthcheck",
            "/proxy/dQw4w9WgXcQ",
            "/streams",
            "/notfound",
        ] {
            assert_eq!(cache_control_for(path), None, "{path}");
        }
    }

    #[test]
    fn piped_per_user_routes_are_never_shared() {
        for path in [
            "/feed",
            "/feed/rss",
            "/subscriptions",
            "/subscribed",
            "/user/delete",
            "/login",
        ] {
            assert!(is_per_user(path), "{path} belongs to one user");
        }
        for path in ["/user/SomeName", "/feed/unauthenticated", "/channel/UC1"] {
            assert!(!is_per_user(path), "{path} is the same for everyone");
        }
    }

    #[test]
    fn extended_routes_are_per_user_unless_listed_as_shared() {
        for path in [
            "/x/feed",
            "/x/history/dQw4w9WgXcQ",
            "/x/youtube/cookies",
            "/x/app/v1/me",
            "/x/a-route-added-later",
            "/user/playlists",
            "/user/playlists/create",
        ] {
            assert!(is_per_user(path), "{path}");
        }
        for path in [
            "/x/openapi.json",
            "/x/streams/youtube/dQw4w9WgXcQ",
            "/x/channels/twitch/someone/videos",
            "/streams/dQw4w9WgXcQ",
        ] {
            assert!(!is_per_user(path), "{path}");
        }
    }
}
