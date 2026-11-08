//! RYD relay client tests against a local fake server.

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
