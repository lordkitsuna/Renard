//! Unit tests of the cookie-session helpers of the web UI routes.

use super::session::WebSession;
use super::tokens::{
    cookie_attributes, cookie_token, csrf_token, is_https_request, parse_form, request_origin_ok,
    sanitize_next, verify_csrf,
};
use crate::client_addr::{self, PeerAddr};
use axum::http::{HeaderMap, header};

/// A valid 64-lowercase-hex session token.
fn test_token() -> String {
    "ab".repeat(32)
}

/// A request header map with the given raw `Cookie` value.
fn cookie_headers(cookie: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(header::COOKIE, cookie.parse().expect("the header parses"));
    headers
}

#[test]
fn cookie_parse_accepts_single_valid_cookie() {
    let token = test_token();
    let headers = cookie_headers(&format!("a=b; rp_session={token}; c=d"));
    assert_eq!(cookie_token(&headers).as_deref(), Some(token.as_str()));
    // The lone cookie without neighbours is accepted as well.
    let headers = cookie_headers(&format!("rp_session={token}"));
    assert_eq!(cookie_token(&headers).as_deref(), Some(token.as_str()));
}

#[test]
fn cookie_parse_rejects_duplicates_and_bad_values() {
    let token = test_token();
    // A second occurrence of the cookie is treated as not signed in.
    let headers = cookie_headers(&format!("rp_session={token}; rp_session={token}"));
    assert_eq!(cookie_token(&headers), None);
    // 63 and 65 characters are not a token.
    let short = &token[..63];
    assert_eq!(
        cookie_token(&cookie_headers(&format!("rp_session={short}"))),
        None
    );
    let long = format!("{token}ab");
    assert_eq!(
        cookie_token(&cookie_headers(&format!("rp_session={long}"))),
        None
    );
    // Uppercase and non-hex bytes are not a token.
    let upper = token.to_uppercase();
    assert_eq!(
        cookie_token(&cookie_headers(&format!("rp_session={upper}"))),
        None
    );
    let not_hex = format!("g{}", &token[1..]);
    assert_eq!(
        cookie_token(&cookie_headers(&format!("rp_session={not_hex}"))),
        None
    );
    // No cookie header at all is not signed in.
    assert_eq!(cookie_token(&HeaderMap::new()), None);
}

#[test]
fn cookie_attributes_without_secure() {
    assert_eq!(
        cookie_attributes(3600, false),
        "HttpOnly; SameSite=Lax; Path=/; Max-Age=3600"
    );
}

#[test]
fn cookie_attributes_with_secure_for_forwarded_https() {
    let mut headers = HeaderMap::new();
    headers.insert(
        "x-forwarded-proto",
        "https".parse().expect("the header parses"),
    );
    let private = PeerAddr(client_addr::Peer::Tcp(
        "127.0.0.1".parse().expect("the address parses"),
    ));
    let public = PeerAddr(client_addr::Peer::Tcp(
        "203.0.113.5".parse().expect("the address parses"),
    ));
    // From a private or loopback peer the forwarded proto is trusted.
    assert!(is_https_request(&headers, private, false));
    assert_eq!(
        cookie_attributes(60, is_https_request(&headers, private, false)),
        "HttpOnly; SameSite=Lax; Path=/; Max-Age=60; Secure"
    );
    // From a public peer the forwarded proto is ignored.
    assert!(!is_https_request(&headers, public, false));
    assert_eq!(cookie_attributes(60, false), cookie_attributes(60, false));
}

#[test]
fn next_sanitizer_accepts_ui_paths() {
    for next in [
        "/ui/",
        "/ui/watch/dQw4w9WgXcQ",
        "/ui/watch/dQw4w9WgXcQ?t=10",
        "/ui/a%20b",
    ] {
        assert_eq!(sanitize_next(next), next, "{next} is safe");
    }
}

#[test]
fn next_sanitizer_rejects_external_and_tricky_values() {
    for next in [
        "",
        "/ui",
        "https://evil.example/",
        "http://localhost/ui/",
        "/ui/../secrets",
        "/ui//watch",
        "/ui/watch:8080",
        "/ui/\\watch",
        "/ui/watch\0x",
        "  /ui/",
    ] {
        assert_eq!(sanitize_next(next), "/ui/", "{next} is refused");
    }
}

#[test]
fn csrf_token_is_stable_and_constant_time_compared() {
    let token = test_token();
    let csrf = csrf_token(&token);
    // Stable, 64 lowercase hex chars.
    assert_eq!(csrf, csrf_token(&token));
    assert_eq!(csrf.len(), 64);
    assert!(csrf.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
    // A different session token yields a different token.
    assert_ne!(csrf, csrf_token(&format!("cd{}", &token[2..])));
    let session = WebSession {
        username: "alice".to_string(),
        csrf: csrf.clone(),
        token_hash: auth::hash_token(&token),
        user_id: uuid::Uuid::nil(),
        user: db::User {
            id: uuid::Uuid::nil(),
            username: "alice".to_string(),
            password_hash: String::new(),
            is_admin: false,
            history_enabled: true,
            created_at: time::OffsetDateTime::UNIX_EPOCH,
        },
        prefs: crate::preferences::UiPrefs::default(),
    };
    assert!(verify_csrf(&session, &csrf));
    assert!(!verify_csrf(&session, ""));
    let wrong = format!("0{}", &csrf[1..]);
    assert!(!verify_csrf(&session, &wrong));
}

#[test]
fn origin_check_matches_host() {
    let private = PeerAddr(client_addr::Peer::Tcp(
        "127.0.0.1".parse().expect("the address parses"),
    ));
    let mut headers = HeaderMap::new();
    headers.insert(
        header::HOST,
        "example.com".parse().expect("the header parses"),
    );
    headers.insert(
        header::ORIGIN,
        "http://example.com".parse().expect("the header parses"),
    );
    assert!(request_origin_ok(&headers, private, false));
    // The comparison is case-insensitive.
    headers.insert(
        header::HOST,
        "Example.COM".parse().expect("the header parses"),
    );
    assert!(request_origin_ok(&headers, private, false));
    // The Referer is used when the Origin header is absent.
    let mut referer = headers.clone();
    referer.remove(header::ORIGIN);
    referer.insert(
        header::REFERER,
        "https://example.com/path/page"
            .parse()
            .expect("the header parses"),
    );
    assert!(request_origin_ok(&referer, private, false));
    // A forwarded host is trusted from a private peer.
    let mut forwarded = HeaderMap::new();
    forwarded.insert(
        header::HOST,
        "front.example.com".parse().expect("the header parses"),
    );
    forwarded.insert(
        "x-forwarded-host",
        "app.example.com".parse().expect("the header parses"),
    );
    forwarded.insert(
        header::ORIGIN,
        "https://app.example.com"
            .parse()
            .expect("the header parses"),
    );
    assert!(request_origin_ok(&forwarded, private, false));
}

#[test]
fn origin_check_rejects_missing_and_mismatch() {
    let private = PeerAddr(client_addr::Peer::Tcp(
        "127.0.0.1".parse().expect("the address parses"),
    ));
    let mut headers = HeaderMap::new();
    headers.insert(
        header::HOST,
        "example.com".parse().expect("the header parses"),
    );
    // Neither Origin nor Referer is a cross-site rejection.
    assert!(!request_origin_ok(&headers, private, false));
    // A different host is a cross-site rejection.
    headers.insert(
        header::ORIGIN,
        "http://evil.example".parse().expect("the header parses"),
    );
    assert!(!request_origin_ok(&headers, private, false));
    // The opaque origin `null` is a cross-site rejection.
    headers.insert(header::ORIGIN, "null".parse().expect("the header parses"));
    assert!(!request_origin_ok(&headers, private, false));
    // A port mismatch is a cross-site rejection.
    headers.insert(
        header::ORIGIN,
        "http://example.com:8080"
            .parse()
            .expect("the header parses"),
    );
    assert!(!request_origin_ok(&headers, private, false));
    // A forwarded host is not trusted from a public peer.
    let public = PeerAddr(client_addr::Peer::Tcp(
        "203.0.113.5".parse().expect("the address parses"),
    ));
    let mut forwarded = headers.clone();
    forwarded.remove(header::ORIGIN);
    forwarded.insert(
        "x-forwarded-host",
        "app.example.com".parse().expect("the header parses"),
    );
    forwarded.insert(
        header::ORIGIN,
        "https://app.example.com"
            .parse()
            .expect("the header parses"),
    );
    assert!(!request_origin_ok(&forwarded, public, false));
}

#[test]
fn form_parse_decodes_percent_and_plus() {
    let fields = parse_form("username=a%20b+&password=x%26y&next=%2Fui%2Fx");
    assert_eq!(fields.get("username").map(String::as_str), Some("a b "));
    assert_eq!(fields.get("password").map(String::as_str), Some("x&y"));
    assert_eq!(fields.get("next").map(String::as_str), Some("/ui/x"));
    // A value may carry further '=' signs and an empty value is allowed.
    let fields = parse_form("a=b=c&empty=");
    assert_eq!(fields.get("a").map(String::as_str), Some("b=c"));
    assert_eq!(fields.get("empty").map(String::as_str), Some(""));
    // Pairs without '=' are ignored.
    let fields = parse_form("orphan&ok=v");
    assert_eq!(fields.len(), 1);
    assert_eq!(fields.get("ok").map(String::as_str), Some("v"));
}
