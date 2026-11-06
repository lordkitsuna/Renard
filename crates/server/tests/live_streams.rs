//! Live tests: `GET /streams` with proxied URLs, and a proxied audio stream
//! served with a range.

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use extractor::RustyPipeExtractor;
use relay::RelayConfig;
use server::app::app;
use server::server_config::ServerConfig;
use tower::ServiceExt;

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn live_streams_are_proxied() {
    let storage_dir =
        std::env::temp_dir().join(format!("rustpiped-live-streams-{}", std::process::id()));
    let extractor = RustyPipeExtractor::new(&storage_dir).expect("the extractor is created");
    let config = ServerConfig::default();
    let router = app(
        &config,
        reqwest::Client::new(),
        extractor,
        RelayConfig::default(),
    );

    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/streams/dQw4w9WgXcQ")
                .body(Body::empty())
                .expect("request builds"),
        )
        .await
        .expect("request succeeds");
    assert_eq!(response.status(), StatusCode::OK, "/streams returns 200");
    let body = to_bytes(response.into_body(), 1 << 20)
        .await
        .expect("body reads");
    let value: serde_json::Value = serde_json::from_slice(&body).expect("the body is JSON");

    for key in [
        "title",
        "description",
        "uploader",
        "thumbnailUrl",
        "category",
        "uploaderVerified",
        "duration",
    ] {
        assert!(
            value.get(key).is_some_and(|v| !v.is_null()),
            "{key} is non-null"
        );
    }
    assert!(
        value.get("uploaderUrl").is_some(),
        "uploaderUrl is present (null is fine)"
    );

    let base = config.public_url.proxy_base();
    let mut https_strings = Vec::new();
    collect_https_strings(&value, "$", &mut https_strings);
    for (path, url) in https_strings {
        assert!(url.starts_with(&base), "{path} is proxied: {url}");
    }

    let audio_url = value["audioStreams"]
        .as_array()
        .expect("audioStreams is an array")
        .iter()
        .find(|stream| {
            stream
                .get("itag")
                .is_some_and(|v| v == &serde_json::json!(140))
        })
        .expect("itag 140 is present")
        .get("url")
        .expect("the stream has a url")
        .as_str()
        .expect("the url is a string");
    // The proxied URL is `{origin}/proxy/...`; keep only the path so the same
    // app can serve it.
    let uri = &audio_url[audio_url.find("/proxy/").expect("the URL is proxied")..];

    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .uri(uri)
                .header(header::RANGE, "bytes=0-1023")
                .body(Body::empty())
                .expect("request builds"),
        )
        .await
        .expect("request succeeds");
    assert_eq!(
        response.status(),
        StatusCode::PARTIAL_CONTENT,
        "the proxied range is 206"
    );
    let bytes = to_bytes(response.into_body(), 4096)
        .await
        .expect("body reads");
    assert_eq!(bytes.len(), 1024, "exactly 1024 bytes");

    let _ = std::fs::remove_dir_all(&storage_dir);
}

/// Collects every `https://` string outside the `description` fields.
fn collect_https_strings(value: &serde_json::Value, path: &str, out: &mut Vec<(String, String)>) {
    match value {
        serde_json::Value::String(s) if path != "description" && s.starts_with("https://") => {
            out.push((path.to_string(), s.clone()));
        }
        serde_json::Value::Object(map) => {
            for (key, item) in map {
                collect_https_strings(item, key, out);
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                collect_https_strings(item, path, out);
            }
        }
        _ => {}
    }
}
