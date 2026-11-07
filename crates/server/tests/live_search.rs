//! Live test: `/search` and `/nextpage/search` with proxied items, and
//! `/suggestions`.

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use extractor::RustyPipeExtractor;
use relay::RelayConfig;
use server::app::app;
use server::server_config::ServerConfig;
use tower::ServiceExt;

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn live_search_is_proxied_and_pages_work() {
    let storage_dir =
        std::env::temp_dir().join(format!("rustpiped-live-search-{}", std::process::id()));
    let extractor = RustyPipeExtractor::new(&storage_dir).expect("the extractor is created");
    let config = ServerConfig::default();
    let router = app(
        &config,
        reqwest::Client::new(),
        extractor,
        RelayConfig::default(),
    );
    let base = config.public_url.proxy_base();

    let (status, value) = get(&router, "/search?q=rick%20astley&filter=videos").await;
    assert_eq!(status, StatusCode::OK, "/search returns 200");
    let items = value["items"].as_array().expect("items is an array");
    assert!(!items.is_empty(), "the search has items");
    for (path, url) in collect_https_strings(&value, "$") {
        assert!(url.starts_with(&base), "{path} is proxied: {url}");
    }

    let nextpage = value["nextpage"]
        .as_str()
        .expect("a nextpage token is present");
    let encoded = url::form_urlencoded::byte_serialize(nextpage.as_bytes()).collect::<String>();
    let (status, value) = get(
        &router,
        &format!("/nextpage/search?q=rick%20astley&nextpage={encoded}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "/nextpage/search returns 200");
    let items = value["items"].as_array().expect("items is an array");
    assert!(!items.is_empty(), "the next page has items");

    let (status, value) = get(&router, "/suggestions?query=rick").await;
    assert_eq!(status, StatusCode::OK, "/suggestions returns 200");
    let suggestions = value.as_array().expect("suggestions is an array");
    assert!(!suggestions.is_empty(), "there are suggestions");

    let _ = std::fs::remove_dir_all(&storage_dir);
}

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn live_music_album_search_returns_album_playlists() {
    let storage_dir =
        std::env::temp_dir().join(format!("rustpiped-live-music-{}", std::process::id()));
    let extractor = RustyPipeExtractor::new(&storage_dir).expect("the extractor is created");
    let config = ServerConfig::default();
    let router = app(
        &config,
        reqwest::Client::new(),
        extractor,
        RelayConfig::default(),
    );

    let (status, value) = get(&router, "/search?q=aespa&filter=music_albums").await;
    assert_eq!(status, StatusCode::OK, "music_albums search returns 200");
    let items = value["items"].as_array().expect("items is an array");
    assert!(items.len() >= 5, "at least five albums: {}", items.len());
    let album_playlists = items
        .iter()
        .filter(|item| {
            item["url"]
                .as_str()
                .is_some_and(|url| url.starts_with("/playlist?list=OLAK5uy_"))
        })
        .count();
    assert!(
        album_playlists * 2 >= items.len(),
        "at least half the items are album playlists: {album_playlists}/{}",
        items.len()
    );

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

/// Collects every `https://` string, tagged with the path where it lives.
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
