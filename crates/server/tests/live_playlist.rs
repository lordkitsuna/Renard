//! Live test: `/playlists/{id}` and `/nextpage/playlists/{id}` with proxied items.

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use extractor::RustyPipeExtractor;
use relay::RelayConfig;
use server::app::app;
use server::server_config::ServerConfig;
use tower::ServiceExt;

const PLAYLIST: &str = "PLbZIPy20-1pN7mqjckepWF78ndb6ci_qi";

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn live_playlist_is_proxied_and_pages_work() {
    let storage_dir =
        std::env::temp_dir().join(format!("rustpiped-live-playlist-{}", std::process::id()));
    let extractor = RustyPipeExtractor::new(&storage_dir).expect("the extractor is created");
    let config = ServerConfig::default();
    let router = app(
        &config,
        reqwest::Client::new(),
        extractor,
        RelayConfig::default(),
    );
    let base = config.public_url.proxy_base();

    // The playlist page: metadata and related streams, everything proxied.
    let (status, value) = get(&router, &format!("/playlists/{PLAYLIST}")).await;
    assert_eq!(status, StatusCode::OK, "/playlists returns 200");
    let name = value["name"].as_str().expect("the playlist has a name");
    assert!(!name.is_empty(), "the playlist name is non-empty");
    let thumbnail = value["thumbnailUrl"]
        .as_str()
        .expect("the playlist has a thumbnail");
    assert!(
        thumbnail.starts_with(&base),
        "the thumbnail is proxied: {thumbnail}"
    );
    let streams = value["relatedStreams"]
        .as_array()
        .expect("relatedStreams is an array");
    assert!(!streams.is_empty(), "the playlist returned streams");
    for (path, url) in collect_https_strings(&value["relatedStreams"], "relatedStreams") {
        assert!(url.starts_with(&base), "{path} is proxied: {url}");
    }

    // The next page of the playlist.
    let nextpage = value["nextpage"]
        .as_str()
        .expect("a nextpage token is present");
    let encoded = url::form_urlencoded::byte_serialize(nextpage.as_bytes()).collect::<String>();
    let (status, value) = get(
        &router,
        &format!("/nextpage/playlists/{PLAYLIST}?nextpage={encoded}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "/nextpage/playlists returns 200");
    let streams = value["relatedStreams"]
        .as_array()
        .expect("relatedStreams is an array");
    assert!(!streams.is_empty(), "the next page returned streams");

    let _ = std::fs::remove_dir_all(&storage_dir);
}

/// Sends a GET through `router` and parses the JSON body into a value,
/// keeping the status.
async fn get(router: &Router, path: &str) -> (StatusCode, serde_json::Value) {
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .uri(path)
                .body(Body::empty())
                .expect("request builds"),
        )
        .await
        .expect("request succeeds");
    let status = response.status();
    let body = to_bytes(response.into_body(), 1 << 20)
        .await
        .expect("body reads");
    let value: serde_json::Value = serde_json::from_slice(&body).expect("the body is JSON");
    (status, value)
}

/// Collects every `https://` string inside `value`, tagged with its path.
fn collect_https_strings(value: &serde_json::Value, path: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    match value {
        serde_json::Value::String(s) if s.starts_with("https://") => {
            out.push((path.to_string(), s.clone()));
        }
        serde_json::Value::Object(map) => {
            for (key, item) in map {
                out.extend(collect_https_strings(item, key));
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                out.extend(collect_https_strings(item, path));
            }
        }
        _ => {}
    }
    out
}
