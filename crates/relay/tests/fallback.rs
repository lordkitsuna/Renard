//! Server fallback behavior: a failing server must fall through to the next.

use tokio::net::TcpListener;

use axum::Router;
use axum::extract::Path;
use axum::http::StatusCode;
use axum::routing::get;
use relay::RelayConfig;
use relay::RelayError;
use relay::SponsorBlockClient;
use serde_json::json;

fn categories() -> Vec<String> {
    ["sponsor", "intro", "outro"]
        .iter()
        .map(ToString::to_string)
        .collect()
}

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

/// Server that answers 500 for every skipSegments request.
fn failing_server() -> Router {
    Router::new().route(
        "/api/skipSegments/{*_path}",
        get(|_: Path<String>| async move { StatusCode::INTERNAL_SERVER_ERROR }),
    )
}

/// Server that answers with a segment list containing `dQw4w9WgXcQ`.
fn working_server() -> Router {
    Router::new().route(
        "/api/skipSegments/{*_path}",
        get(|_: Path<String>| async move {
            axum::response::Json(json!([
                {"videoID": "other", "segment": [0.0, 1.0]},
                {"videoID": "dQw4w9WgXcQ", "segment": [5.0, 9.0]},
            ]))
        }),
    )
}

#[tokio::test]
async fn falls_through_to_second_server_when_first_is_unreachable() {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("binds a local port");
    let address = listener.local_addr().expect("bound address");
    drop(listener);
    let working = serve(working_server()).await;
    let client = SponsorBlockClient::new(RelayConfig {
        sponsorblock_servers: vec![format!("http://{address}"), working],
        ..RelayConfig::default()
    });

    let value = client
        .sponsors("dQw4w9WgXcQ", &categories(), None)
        .await
        .expect("the second server answers");

    assert_eq!(
        value,
        json!({"videoID": "dQw4w9WgXcQ", "segment": [5.0, 9.0]}),
        "the matching segment comes from the working server"
    );
}

#[tokio::test]
async fn falls_through_to_second_server_when_first_fails() {
    let failing = serve(failing_server()).await;
    let working = serve(working_server()).await;
    let client = SponsorBlockClient::new(RelayConfig {
        sponsorblock_servers: vec![failing, working],
        ..RelayConfig::default()
    });

    let value = client
        .sponsors("dQw4w9WgXcQ", &categories(), None)
        .await
        .expect("the second server answers");

    assert_eq!(
        value,
        json!({"videoID": "dQw4w9WgXcQ", "segment": [5.0, 9.0]}),
        "a 500 falls through to the next server"
    );
}

#[tokio::test]
async fn an_oversized_answer_is_refused() {
    // A valid JSON list padded past the relay's body cap (8 MiB).
    let padding = "x".repeat(9 * 1024 * 1024);
    let body = format!(r#"[{{"videoID":"dQw4w9WgXcQ","pad":"{padding}"}}]"#);
    let huge = serve(Router::new().route(
        "/api/skipSegments/{*_path}",
        get(move |_: Path<String>| {
            let body = body.clone();
            async move { body }
        }),
    ))
    .await;
    let client = SponsorBlockClient::new(RelayConfig {
        sponsorblock_servers: vec![huge],
        ..RelayConfig::default()
    });

    let error = client
        .sponsors("dQw4w9WgXcQ", &categories(), None)
        .await
        .expect_err("the body is over the cap");

    assert!(
        matches!(error, RelayError::InvalidJson),
        "an oversized answer is not parsed, got {error:?}"
    );
}

#[tokio::test]
async fn all_servers_down_gives_all_servers_down() {
    let failing = serve(failing_server()).await;
    let client = SponsorBlockClient::new(RelayConfig {
        sponsorblock_servers: vec![failing.clone(), failing],
        ..RelayConfig::default()
    });

    let error = client
        .sponsors("dQw4w9WgXcQ", &categories(), None)
        .await
        .expect_err("every server failed");

    assert!(
        matches!(error, RelayError::AllServersDown),
        "all servers failing is AllServersDown, got {error:?}"
    );
}
