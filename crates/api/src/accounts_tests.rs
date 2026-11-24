//! Unit tests for the bearer token extraction of the account routes.

use axum::http::HeaderMap;
use axum::http::header;

use super::{key_from_headers, token_from_headers};

fn headers_with(value: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(header::AUTHORIZATION, value.parse().expect("header parses"));
    headers
}

#[test]
fn raw_token_is_accepted() {
    let headers = headers_with("token-123");
    assert_eq!(token_from_headers(&headers).as_deref(), Some("token-123"));
}

#[test]
fn bearer_prefix_is_stripped() {
    let headers = headers_with("Bearer token-123");
    assert_eq!(token_from_headers(&headers).as_deref(), Some("token-123"));
}

#[test]
fn bearer_prefix_is_case_insensitive() {
    let headers = headers_with("bEAReR  token-123");
    assert_eq!(token_from_headers(&headers).as_deref(), Some("token-123"));
}

#[test]
fn surrounding_whitespace_is_trimmed() {
    let headers = headers_with("  token-123  ");
    assert_eq!(token_from_headers(&headers).as_deref(), Some("token-123"));
}

#[test]
fn empty_token_is_rejected() {
    let blanks = headers_with("   ");
    assert!(token_from_headers(&blanks).is_none());
    let bare_bearer = headers_with("Bearer ");
    assert!(token_from_headers(&bare_bearer).is_none());
}

#[test]
fn missing_header_is_rejected() {
    let headers = HeaderMap::new();
    assert!(token_from_headers(&headers).is_none());
}

#[test]
fn key_scheme_is_parsed() {
    assert_eq!(
        key_from_headers(&headers_with("Key rpk_abc")),
        Some("rpk_abc")
    );
    assert_eq!(
        key_from_headers(&headers_with("key rpk_abc")),
        Some("rpk_abc")
    );
    assert_eq!(
        key_from_headers(&headers_with("  Key  rpk_abc  ")),
        Some("rpk_abc")
    );
}

#[test]
fn key_scheme_absent_is_none() {
    assert!(key_from_headers(&headers_with("Bearer tok")).is_none());
    assert!(key_from_headers(&headers_with("tok")).is_none());
    assert!(key_from_headers(&headers_with("Key")).is_none());
    assert!(key_from_headers(&headers_with("Key ")).is_none());
    assert!(key_from_headers(&HeaderMap::new()).is_none());
}
