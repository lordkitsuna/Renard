//! Unit tests for the transport helpers. URLs in these tests are fake
//! hosts; the module under test never echoes a URL back anyway.

use super::*;
use futures_util::StreamExt;

#[test]
fn sabr_query_serializes_with_wire_names() {
    // reqwest's `.query()` serializes with the field names (after serde
    // renames); a JSON round-trip proves the same renames apply.
    let query = SabrQuery::new("AbCd1234".to_string(), 7);
    let json = serde_json::to_value(&query).expect("the query is plain data");
    assert_eq!(
        json,
        serde_json::json!({"alr": "yes", "cpn": "AbCd1234", "rn": 7}),
        "the query uses the wire parameter names alr/cpn/rn"
    );
}

#[test]
fn transport_error_display_is_kind_and_message_only() {
    let error = TransportError::new("http-status", &"server returned HTTP 403");
    assert_eq!(
        error.to_string(),
        "http-status: server returned HTTP 403",
        "Display shows kind and message"
    );
}

#[tokio::test(start_paused = true)]
async fn idle_timeout_fires_on_a_stalled_stream() {
    let stalled = futures_util::stream::pending::<Result<bytes::Bytes, reqwest::Error>>();
    let mut guarded = std::pin::pin!(stream_with_idle_timeout(stalled));
    // Nothing arrives; advancing well past the idle window yields the
    // error. The first poll arms the timer, so advance once and re-poll.
    let pending = tokio::time::timeout(std::time::Duration::from_millis(1), guarded.next()).await;
    assert!(pending.is_err(), "a stalled stream yields nothing at first");
    tokio::time::advance(std::time::Duration::from_secs(READ_IDLE_TIMEOUT_SECS + 1)).await;
    let first = guarded.next().await;
    let Some(Err(error)) = first else {
        panic!("the stalled stream must end with a read-timeout error");
    };
    assert_eq!(error.kind(), "read-timeout");
}

#[tokio::test]
async fn idle_timeout_passes_chunks_through() {
    let chunks: Vec<Result<bytes::Bytes, reqwest::Error>> = vec![
        Ok(bytes::Bytes::from_static(b"abc")),
        Ok(bytes::Bytes::from_static(b"d")),
    ];
    let mut guarded = std::pin::pin!(stream_with_idle_timeout(futures_util::stream::iter(chunks)));
    let got_a = guarded.next().await;
    assert!(matches!(got_a, Some(Ok(b)) if b == "abc"));
    let got_b = guarded.next().await;
    assert!(matches!(got_b, Some(Ok(b)) if b == "d"));
    assert!(guarded.next().await.is_none(), "the stream ends cleanly");
}

#[test]
fn transport_response_debug_hides_everything_but_status() {
    // The Debug output must not be able to carry content types or chunks.
    let response = TransportResponse {
        status: 200,
        content_type: Some(ACCEPT_CONTENT_TYPE.to_string()),
        body: Box::pin(futures_util::stream::empty()),
    };
    let shown = format!("{response:?}");
    assert_eq!(shown, "TransportResponse { status: 200, .. }");
}

#[tokio::test(start_paused = true)]
async fn idle_timeout_wakes_a_waiting_reader_by_itself() {
    // The armed timer must register a waker: a reader parked on a
    // stalled body gets the timeout error without any other wake-up.
    let stalled = futures_util::stream::pending::<Result<bytes::Bytes, reqwest::Error>>();
    let mut guarded = std::pin::pin!(stream_with_idle_timeout(stalled));
    // The outer timeout's own wake-up would re-poll the idle timer too,
    // so the check is WHEN the error arrives (paused clock): at the idle
    // mark, not at the outer deadline.
    let started = tokio::time::Instant::now();
    let outer = std::time::Duration::from_secs(READ_IDLE_TIMEOUT_SECS * 2);
    let first = tokio::time::timeout(outer, guarded.next())
        .await
        .expect("the idle timer wakes the reader before the outer timeout");
    assert!(
        started.elapsed() < std::time::Duration::from_secs(READ_IDLE_TIMEOUT_SECS + 1),
        "the idle timer itself woke the reader, after {:?}",
        started.elapsed()
    );
    let Some(Err(error)) = first else {
        panic!("the stalled stream must end with a read-timeout error");
    };
    assert_eq!(error.kind(), "read-timeout");
}
