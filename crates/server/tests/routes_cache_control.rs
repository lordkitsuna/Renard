//! Cache-Control header tests for the public API routes.

mod common;

use axum::http::StatusCode;
use common::{cache_control, get, get_with_relay, relay_config, relay_server, serve};

#[tokio::test]
async fn config_sets_a_daily_cache() {
    let response = get("/config").await;
    assert_eq!(response.status(), StatusCode::OK, "/config returns 200");
    assert_eq!(
        cache_control(&response).as_deref(),
        Some("public, max-age=86400"),
        "/config is cached for a day"
    );
}

#[tokio::test]
async fn trending_sets_an_hourly_cache() {
    let response = get("/trending").await;
    assert_eq!(response.status(), StatusCode::OK, "/trending returns 200");
    assert_eq!(
        cache_control(&response).as_deref(),
        Some("public, max-age=3600"),
        "/trending is cached for an hour"
    );
}

#[tokio::test]
async fn playlist_sets_a_ten_minute_cache() {
    let response = get("/playlists/PLbZIPy20-1pN7mqjckepWF78ndb6ci_qi").await;
    assert_eq!(response.status(), StatusCode::OK, "/playlists returns 200");
    assert_eq!(
        cache_control(&response).as_deref(),
        Some("public, max-age=600"),
        "/playlists is cached for ten minutes"
    );
}

#[tokio::test]
async fn comments_set_a_twenty_minute_cache() {
    let response = get("/comments/dQw4w9WgXcQ").await;
    assert_eq!(response.status(), StatusCode::OK, "/comments returns 200");
    assert_eq!(
        cache_control(&response).as_deref(),
        Some("public, max-age=1200"),
        "/comments is cached for twenty minutes"
    );
}

#[tokio::test]
async fn sponsors_set_an_hourly_cache() {
    let server = serve(relay_server()).await;
    let response = get_with_relay(
        "/sponsors/dQw4w9WgXcQ?category=%5B%22sponsor%22%5D",
        relay_config(&server),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK, "/sponsors returns 200");
    assert_eq!(
        cache_control(&response).as_deref(),
        Some("public, max-age=3600"),
        "/sponsors is cached for an hour"
    );
}

#[tokio::test]
async fn an_invalid_video_id_has_no_cache_header() {
    let response = get("/streams/notanid").await;
    assert_eq!(
        response.status(),
        StatusCode::BAD_REQUEST,
        "an invalid video ID is rejected with 400"
    );
    assert_eq!(
        cache_control(&response).as_deref(),
        None,
        "a 400 response is not cached"
    );
}

/// A guest's `/streams` answer stays shareable, but says it depends on
/// the credentials: a signed-in viewer's own answer (`private, no-store`)
/// must never come out of a shared cache for someone else
/// (fix-kept-streams).
#[tokio::test]
async fn a_guest_streams_answer_is_shared_but_varies_on_credentials() {
    let response = get(&format!("/streams/{}", common::WATCHABLE_VIDEO)).await;
    assert_eq!(response.status(), StatusCode::OK, "/streams returns 200");
    assert_eq!(
        cache_control(&response).as_deref(),
        Some("public, s-maxage=21540, max-age=30"),
        "a guest answer keeps its shared cache time"
    );
    assert_eq!(
        response
            .headers()
            .get(axum::http::header::VARY)
            .and_then(|value| value.to_str().ok()),
        Some("Cookie, Authorization"),
        "the answer varies on the viewer's credentials"
    );
}
