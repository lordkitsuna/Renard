//! Concurrent cache misses for one key share a single upstream request.

use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use axum::Router;
use axum::extract::Path;
use axum::routing::get;
use relay::DeArrowClient;
use relay::RelayConfig;
use relay::SponsorBlockClient;
use serde_json::json;
use tokio::net::TcpListener;

/// Starts `app` on a random loopback port and returns its base URL.
async fn serve(app: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("binds a local port");
    let address = listener.local_addr().expect("bound address");
    tokio::spawn(async move {
        axum::serve(listener, app)
            .await
            .expect("the local test server runs");
    });
    format!("http://{address}")
}

/// A server that answers both relay routes and counts every request.
fn counting_server(hits: &Arc<AtomicUsize>) -> Router {
    let sponsor_hits = Arc::clone(hits);
    let branding_hits = Arc::clone(hits);
    Router::new()
        .route(
            "/api/skipSegments/{*_path}",
            get(move |_: Path<String>| {
                let hits = Arc::clone(&sponsor_hits);
                async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    axum::response::Json(json!([
                        {"videoID": "dQw4w9WgXcQ", "segment": [5.0, 9.0]},
                    ]))
                }
            }),
        )
        .route(
            "/api/branding/{*_path}",
            get(move |_: Path<String>| {
                let hits = Arc::clone(&branding_hits);
                async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    axum::response::Json(json!({
                        "dQw4w9WgXcQ": {"titles": [], "thumbnails": []},
                    }))
                }
            }),
        )
}

fn config(server: String) -> RelayConfig {
    RelayConfig {
        sponsorblock_servers: vec![server],
        ..RelayConfig::default()
    }
}

#[tokio::test]
async fn concurrent_sponsor_misses_send_one_request() {
    let hits = Arc::new(AtomicUsize::new(0));
    let server = serve(counting_server(&hits)).await;
    let client = SponsorBlockClient::new(config(server));
    let categories = vec!["sponsor".to_string()];

    let (first, second) = tokio::join!(
        client.sponsors("dQw4w9WgXcQ", &categories, None),
        client.sponsors("dQw4w9WgXcQ", &categories, None),
    );

    let first = first.expect("the first caller gets the segments");
    let second = second.expect("the second caller gets the segments");
    assert_eq!(first, second, "both callers see the same answer");
    assert_eq!(
        hits.load(Ordering::SeqCst),
        1,
        "the second miss waits for the first request instead of sending its own"
    );
}

#[tokio::test]
async fn concurrent_dearrow_misses_send_one_request() {
    let hits = Arc::new(AtomicUsize::new(0));
    let server = serve(counting_server(&hits)).await;
    let client = DeArrowClient::new(config(server));
    let ids = vec!["dQw4w9WgXcQ".to_string()];

    let (first, second) = tokio::join!(
        client.dearrow(&ids, str::to_owned),
        client.dearrow(&ids, str::to_owned),
    );

    assert_eq!(first, second, "both callers see the same answer");
    assert!(
        first
            .get("dQw4w9WgXcQ")
            .is_some_and(|value| !value.is_null()),
        "the id is answered: {first:?}"
    );
    assert_eq!(
        hits.load(Ordering::SeqCst),
        1,
        "the second miss waits for the first request instead of sending its own"
    );
}
