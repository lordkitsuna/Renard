//! RYD relay client tests against a local fake server.

use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::StatusCode;
use axum::response::Json;
use axum::routing::get;
use relay::RelayConfig;
use relay::RydClient;
use serde_json::json;
use tokio::net::TcpListener;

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

fn ryd_config(url: &str) -> RelayConfig {
    RelayConfig {
        ryd_url: url.to_string(),
        ..RelayConfig::default()
    }
}

/// A RYD server that always answers `{"rating": rating}`.
fn rating_server(rating: f64) -> Router {
    Router::new().route(
        "/votes",
        get(move |_: ()| async move { Json(json!({"rating": rating})) }),
    )
}

#[tokio::test]
async fn rating_returns_the_value_from_the_api() {
    let url = serve(rating_server(4.0)).await;
    let client = RydClient::new(ryd_config(&url));

    let rating = client.rating("dQw4w9WgXcQ").await;

    assert_eq!(rating, Some(4.0), "a 200 with rating 4.0 gives Some(4.0)");
}

#[tokio::test]
async fn rating_returns_none_on_server_error() {
    let app = Router::new().route(
        "/votes",
        get(|_: ()| async move { StatusCode::INTERNAL_SERVER_ERROR }),
    );
    let url = serve(app).await;
    let client = RydClient::new(ryd_config(&url));

    let rating = client.rating("dQw4w9WgXcQ").await;

    assert_eq!(rating, None, "a 500 response gives None");
}

#[tokio::test]
async fn rating_returns_none_on_garbage_body() {
    let app = Router::new().route(
        "/votes",
        get(|_: ()| async move {
            axum::response::Response::builder()
                .status(StatusCode::OK)
                .body(Body::from("not json"))
                .expect("response builds")
        }),
    );
    let url = serve(app).await;
    let client = RydClient::new(ryd_config(&url));

    let rating = client.rating("dQw4w9WgXcQ").await;

    assert_eq!(rating, None, "a non-JSON body gives None");
}

#[tokio::test]
async fn rating_returns_none_when_the_server_is_too_slow() {
    let app = Router::new().route(
        "/votes",
        get(|_: ()| async move {
            tokio::time::sleep(Duration::from_millis(500)).await;
            axum::response::Json(json!({"rating": 4.0}))
        }),
    );
    let url = serve(app).await;
    let client = RydClient::new(RelayConfig {
        ryd_url: url,
        ryd_timeout: Duration::from_millis(50),
        ..RelayConfig::default()
    });

    let rating = client.rating("dQw4w9WgXcQ").await;

    assert_eq!(
        rating, None,
        "a response that exceeds the timeout gives None"
    );
}

/// A RYD server that counts its requests and answers `status`, with
/// `{"rating": 4.0}` as the body.
fn counting_ryd_server(hits: &Arc<AtomicUsize>, status: StatusCode) -> Router {
    let hits = Arc::clone(hits);
    Router::new().route(
        "/votes",
        get(move |_: ()| {
            let hits = Arc::clone(&hits);
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                (status, Json(json!({"rating": 4.0})))
            }
        }),
    )
}

#[tokio::test]
async fn rating_is_cached_per_video_id() {
    let hits = Arc::new(AtomicUsize::new(0));
    let url = serve(counting_ryd_server(&hits, StatusCode::OK)).await;
    let client = RydClient::new(ryd_config(&url));

    let (first, second) = tokio::join!(client.rating("dQw4w9WgXcQ"), client.rating("dQw4w9WgXcQ"));
    let third = client.rating("dQw4w9WgXcQ").await;

    assert_eq!(first, Some(4.0), "the first caller gets the rating");
    assert_eq!(second, first, "the concurrent caller shares it");
    assert_eq!(third, first, "a later caller reads the cache");
    assert_eq!(hits.load(Ordering::SeqCst), 1, "one upstream request");
    client.rating("jNQXAC9IVRw").await;
    assert_eq!(
        hits.load(Ordering::SeqCst),
        2,
        "another video id is its own entry"
    );
}

#[tokio::test]
async fn a_failed_rating_is_not_cached() {
    let hits = Arc::new(AtomicUsize::new(0));
    let url = serve(counting_ryd_server(
        &hits,
        StatusCode::INTERNAL_SERVER_ERROR,
    ))
    .await;
    let client = RydClient::new(ryd_config(&url));

    assert_eq!(client.rating("dQw4w9WgXcQ").await, None, "a 500 gives None");
    assert_eq!(client.rating("dQw4w9WgXcQ").await, None, "so does a retry");
    assert_eq!(
        hits.load(Ordering::SeqCst),
        2,
        "each call after a failure asks upstream again"
    );
}
