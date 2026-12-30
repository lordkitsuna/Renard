//! Unit tests for the proxy's error answers.

use axum::http::StatusCode;
use axum::http::header;
use axum::response::IntoResponse;

use super::{ProxyError, refuse_redirect};

#[test]
fn a_refused_redirect_is_the_upstream_failing() {
    let response = ProxyError::RedirectRefused.into_response();
    assert_eq!(
        response.status(),
        StatusCode::BAD_GATEWAY,
        "a redirect the proxy will not follow is a 502, not a client error"
    );
}

#[test]
fn an_unsatisfiable_range_names_the_length() {
    let response = ProxyError::RangeNotSatisfiable(Some(1000)).into_response();
    assert_eq!(response.status(), StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(
        response
            .headers()
            .get(header::CONTENT_RANGE)
            .and_then(|value| value.to_str().ok()),
        Some("bytes */1000"),
        "a 416 says how long the file is"
    );
    let unknown = ProxyError::RangeNotSatisfiable(None).into_response();
    assert_eq!(unknown.status(), StatusCode::RANGE_NOT_SATISFIABLE);
    assert!(
        unknown.headers().get(header::CONTENT_RANGE).is_none(),
        "no length known, no Content-Range"
    );
}

#[test]
fn only_real_redirects_are_refused() {
    for status in [
        StatusCode::MOVED_PERMANENTLY,
        StatusCode::FOUND,
        StatusCode::TEMPORARY_REDIRECT,
        StatusCode::PERMANENT_REDIRECT,
    ] {
        assert!(
            matches!(refuse_redirect(status), Err(ProxyError::RedirectRefused)),
            "{status} is refused"
        );
    }
    for status in [
        StatusCode::OK,
        StatusCode::PARTIAL_CONTENT,
        StatusCode::NOT_MODIFIED,
        StatusCode::NOT_FOUND,
    ] {
        assert!(refuse_redirect(status).is_ok(), "{status} passes");
    }
}
