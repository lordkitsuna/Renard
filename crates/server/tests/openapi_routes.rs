//! `GET /x/openapi.json` (media-server integration, 12-11): the document is
//! served, is OpenAPI 3.1, and every path and method in it is a real route
//! (a handler answers JSON; the router's own 404/405 for unknown routes has
//! no JSON body). Runs without a database or network: the placeholder
//! values are rejected before any upstream request.

mod common;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use common::accounts::{app, delete, get_text, patch, post, put};
use server::server_config::ServerConfig;
use tower::ServiceExt;

/// A concrete value for each path placeholder.
fn fill(path: &str) -> String {
    // The live chats would be joined and never end: ids they refuse.
    let path = if path.starts_with("/x/chat/") {
        path.replace("{videoId}", "x").replace("{login}", "-")
    } else {
        path.to_owned()
    };
    path.replace("{service}", "youtube")
        .replace("{id}", "1")
        .replace("{videoId}", "dQw4w9WgXcQ")
        .replace("{playlistId}", "PL1")
        // Too short to be a login and not numeric: both Twitch routes
        // refuse these before asking Twitch.
        .replace("{login}", "a")
        .replace("{vodId}", "abc")
        .replace("{linkId}", "1")
        .replace("{itag}", "140")
        .replace("{name}", "chunked")
}

#[tokio::test]
async fn the_openapi_document_is_served_and_matches_the_routes() {
    let router = app(&ServerConfig::default(), None);
    let response = router
        .clone()
        .oneshot(
            Request::get("/x/openapi.json")
                .body(Body::empty())
                .expect("the request builds"),
        )
        .await
        .expect("the request succeeds");
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("the body reads");
    let doc: serde_json::Value = serde_json::from_slice(&bytes).expect("JSON");
    assert_eq!(doc["openapi"], "3.1.0");
    assert_eq!(
        doc,
        serde_json::from_str::<serde_json::Value>(api::openapi::OPENAPI_JSON).expect("parses"),
        "the served document is docs/openapi.json"
    );
    let paths = doc["paths"].as_object().expect("paths");
    assert!(paths.len() >= 18, "the media-server routes are covered");
    for path in paths.keys() {
        assert!(
            !fill(path).contains('{'),
            "{path}: every placeholder gets a value"
        );
    }
    for (path, item) in paths {
        if path == "/x/openapi.json" {
            continue;
        }
        let concrete = fill(path);
        for method in item.as_object().expect("a path item").keys() {
            // `x-` keys are OpenAPI extensions (x-extension), not methods.
            if method.starts_with("x-") {
                continue;
            }
            let (status, body) = match method.as_str() {
                // A GET may be refused before its handler with a plain-text
                // 400 (the HLS variants' required query): routed all the same.
                "get" => {
                    let (status, text, _) = get_text(router.clone(), &concrete, None).await;
                    let body = serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
                    (status, body)
                }
                "post" => post(router.clone(), &concrete, "{}", None).await,
                "put" => put(router.clone(), &concrete, "{}", None).await,
                "patch" => patch(router.clone(), &concrete, "{}", None).await,
                "delete" => delete(router.clone(), &concrete, None).await,
                other => panic!("{path}: unexpected method {other}"),
            };
            assert_ne!(
                status,
                StatusCode::METHOD_NOT_ALLOWED,
                "{method} {path} is routed"
            );
            let answered = status != StatusCode::NOT_FOUND || body.get("error").is_some();
            assert!(
                answered,
                "{method} {path} ({concrete}) is routed: {status} {body}"
            );
        }
    }
}

#[test]
fn every_schema_reference_resolves() {
    let doc: serde_json::Value = serde_json::from_str(api::openapi::OPENAPI_JSON).expect("parses");
    let text = api::openapi::OPENAPI_JSON;
    for (start, _) in text.match_indices("\"$ref\": \"#/components/") {
        let rest = &text[start + "\"$ref\": \"#/".len()..];
        let target = &rest[..rest.find('"').expect("a closing quote")];
        let mut node = &doc;
        for part in target.split('/') {
            node = node
                .get(part)
                .unwrap_or_else(|| panic!("{target} resolves"));
        }
    }
}
