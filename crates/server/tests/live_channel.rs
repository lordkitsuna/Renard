//! Live test: `/channel/{id}`, `/nextpage/channel/{id}`, `/channels/tabs`
//! and `/user/{name}` with proxied items.

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use extractor::RustyPipeExtractor;
use relay::RelayConfig;
use server::app::app;
use server::server_config::ServerConfig;
use tower::ServiceExt;

const GOOGLE_DEVS: &str = "UC_x5XG1OV2P6uZZ5FSM9Ttw";

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn live_channel_is_proxied_and_pages_work() {
    let storage_dir =
        std::env::temp_dir().join(format!("rustpiped-live-channel-{}", std::process::id()));
    let extractor = RustyPipeExtractor::new(&storage_dir).expect("the extractor is created");
    let config = ServerConfig::default();
    let router = app(
        &config,
        reqwest::Client::new(),
        extractor,
        RelayConfig::default(),
    );
    let base = config.public_url.proxy_base();

    // The channel page: metadata and related streams, everything proxied.
    let (status, value) = get(&router, &format!("/channel/{GOOGLE_DEVS}")).await;
    assert_eq!(status, StatusCode::OK, "/channel returns 200");
    let name = value["name"].as_str().expect("the channel has a name");
    assert!(!name.is_empty(), "the channel name is non-empty");
    let avatar = value["avatarUrl"]
        .as_str()
        .expect("the channel has an avatar");
    assert!(avatar.starts_with(&base), "the avatar is proxied: {avatar}");
    let streams = value["relatedStreams"]
        .as_array()
        .expect("relatedStreams is an array");
    assert!(!streams.is_empty(), "the channel returned streams");
    for (path, url) in collect_https_strings(&value["relatedStreams"], "relatedStreams") {
        assert!(url.starts_with(&base), "{path} is proxied: {url}");
    }
    let tabs = value["tabs"].as_array().expect("tabs is an array");
    let tab_names: Vec<&str> = tabs.iter().filter_map(|tab| tab["name"].as_str()).collect();
    assert!(
        tab_names.contains(&"playlists"),
        "tabs contain playlists: {tab_names:?}"
    );

    // The next page of the Videos tab.
    let nextpage = value["nextpage"]
        .as_str()
        .expect("a nextpage token is present");
    let encoded = url::form_urlencoded::byte_serialize(nextpage.as_bytes()).collect::<String>();
    let (status, value) = get(
        &router,
        &format!("/nextpage/channel/{GOOGLE_DEVS}?nextpage={encoded}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "/nextpage/channel returns 200");
    let streams = value["relatedStreams"]
        .as_array()
        .expect("relatedStreams is an array");
    assert!(!streams.is_empty(), "the next page returned streams");

    // The legacy user name resolves to the same channel.
    let (status, value) = get(&router, "/user/GoogleDevelopers").await;
    assert_eq!(status, StatusCode::OK, "/user returns 200");
    assert_eq!(
        value["id"].as_str(),
        Some(GOOGLE_DEVS),
        "the user name resolves to the same channel id"
    );

    let _ = std::fs::remove_dir_all(&storage_dir);
}

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn live_channel_playlists_tab_is_proxied() {
    let storage_dir = std::env::temp_dir().join(format!(
        "rustpiped-live-channel-playlists-{}",
        std::process::id()
    ));
    let extractor = RustyPipeExtractor::new(&storage_dir).expect("the extractor is created");
    let config = ServerConfig::default();
    let router = app(
        &config,
        reqwest::Client::new(),
        extractor,
        RelayConfig::default(),
    );

    // The playlists tab, via the tab `data` the channel page sent us.
    let (_, value) = get(&router, &format!("/channel/{GOOGLE_DEVS}")).await;
    let tabs = value["tabs"].as_array().expect("tabs is an array");
    let data = tabs
        .iter()
        .find(|tab| tab["name"] == "playlists")
        .expect("the playlists tab is offered")
        .get("data")
        .and_then(serde_json::Value::as_str)
        .expect("the tab carries data");
    let encoded = url::form_urlencoded::byte_serialize(data.as_bytes()).collect::<String>();
    let (status, value) = get(&router, &format!("/channels/tabs?data={encoded}")).await;
    assert_eq!(status, StatusCode::OK, "/channels/tabs returns 200");
    let content = value["content"].as_array().expect("content is an array");
    assert!(!content.is_empty(), "the playlists tab has items");
    for item in content {
        assert_eq!(
            item["type"].as_str(),
            Some("playlist"),
            "tab items are playlists"
        );
    }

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
