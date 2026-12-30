//! Unit tests for the SABR segment URL signing and verification, the
//! owner address bucketing and the path/format parsing helpers.

use std::future::Future;
use std::net::IpAddr;
use std::pin::Pin;

use sabr::FormatDescription;

use super::*;

const SID: &str = "0123456789abcdef0123456789abcdef";
const SECRET: &str = "unit-test-secret";
const NOW: u64 = 1_700_000_000;

/// Splits a generated URL back into the path and decoded query pairs the
/// handler would see.
fn split(url: &str) -> (String, Vec<(String, String)>) {
    let (href, query) = url.split_once('?').expect("a signed URL has a query");
    // The handler verifies against the request path, not the absolute URL.
    let path = &href[href.find("/proxy").expect("the URL is under /proxy")..];
    let pairs = url::form_urlencoded::parse(query.as_bytes())
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    (path.to_string(), pairs)
}

#[test]
fn signed_url_carries_expiry_and_hash_and_verifies() {
    let url = signed_sabr_url(
        "https://example.com/proxy",
        SID,
        137,
        1_700,
        "3",
        Some(SECRET),
        NOW,
    );
    assert!(
        url.starts_with(&format!("https://example.com/proxy/sabr/{SID}/137_1700/3?")),
        "the URL is the proxy path with a query: {url}"
    );
    let (path, pairs) = split(&url);
    assert_eq!(path, sabr_public_path(SID, 137, 1_700, "3"));
    assert!(
        pairs.iter().any(|(key, value)| {
            key == "expire" && value.parse::<u64>().ok() == Some(NOW + SABR_URL_TTL_SECS)
        }),
        "the URL carries its expiry"
    );
    assert!(
        pairs.iter().any(|(key, _)| key == "qhash"),
        "a configured secret adds the hash"
    );
    assert!(
        verify_signed(&path, &pairs, Some(SECRET), NOW).is_ok(),
        "the handler accepts its own URL"
    );
    assert!(
        !url.contains(SECRET),
        "the secret itself is never part of the URL"
    );
}

#[test]
fn url_without_secret_verifies_without_secret() {
    let url = signed_sabr_url(
        "https://example.com/proxy",
        SID,
        137,
        1_700,
        "init",
        None,
        NOW,
    );
    let (path, pairs) = split(&url);
    assert!(
        !pairs.iter().any(|(key, _)| key == "qhash"),
        "no secret means no hash"
    );
    assert!(verify_signed(&path, &pairs, None, NOW).is_ok());
    assert!(
        verify_signed(&path, &pairs, Some(SECRET), NOW).is_err(),
        "a server with a secret refuses the unsigned URL"
    );
}

#[test]
fn tampered_or_expired_urls_are_refused() {
    let url = signed_sabr_url(
        "https://example.com/proxy",
        SID,
        137,
        1_700,
        "3",
        Some(SECRET),
        NOW,
    );
    let (path, pairs) = split(&url);
    let tampered: Vec<(String, String)> = pairs
        .iter()
        .map(|(key, value)| {
            if key == "qhash" {
                (key.clone(), "deadbeef".to_string())
            } else {
                (key.clone(), value.clone())
            }
        })
        .collect();
    assert!(
        verify_signed(&path, &tampered, Some(SECRET), NOW).is_err(),
        "a wrong hash is refused"
    );
    let other_segment: Vec<(String, String)> = pairs
        .iter()
        .map(|(key, value)| {
            if key == "expire" {
                (key.clone(), (NOW + SABR_URL_TTL_SECS + 1).to_string())
            } else {
                (key.clone(), value.clone())
            }
        })
        .collect();
    assert!(
        verify_signed(&path, &other_segment, Some(SECRET), NOW).is_err(),
        "extending the expiry breaks the hash"
    );
    assert!(
        verify_signed(
            &format!("/proxy/sabr/{SID}/137_1700/4"),
            &pairs,
            Some(SECRET),
            NOW,
        )
        .is_err(),
        "the hash covers the path: one segment cannot address another"
    );
    let past = format!("expire={}", NOW - 1);
    let expired_pairs: Vec<(String, String)> = url::form_urlencoded::parse(past.as_bytes())
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    assert!(
        verify_signed(&path, &expired_pairs, None, NOW).is_err(),
        "a past expiry is refused"
    );
    assert!(
        verify_signed(&path, &[], None, NOW).is_err(),
        "a URL without any expiry is refused"
    );
    assert!(
        verify_signed(
            &path,
            &[("expire".to_string(), "nope".to_string())],
            None,
            NOW
        )
        .is_err(),
        "an unparseable expiry is refused"
    );
}

#[test]
fn formats_parse_and_reject() {
    assert_eq!(parse_format("137_1700"), Some((137, 1_700)));
    assert_eq!(parse_format("init"), None, "init is not a format");
    assert_eq!(parse_format("0_1700"), None, "itag 0 never exists");
    assert_eq!(parse_format("x_1700"), None);
    assert_eq!(parse_format("137"), None);
    assert_eq!(parse_format("-1_1700"), None);
}

#[test]
fn address_buckets_group_by_network() {
    let v4: IpAddr = "203.0.113.7".parse().expect("an address");
    let same: IpAddr = "203.0.113.99".parse().expect("an address");
    let other: IpAddr = "203.0.114.7".parse().expect("an address");
    assert_eq!(
        address_bucket(Some(v4)),
        address_bucket(Some(same)),
        "one /24 shares one bucket"
    );
    assert_ne!(
        address_bucket(Some(v4)),
        address_bucket(Some(other)),
        "another /24 is another bucket"
    );
    let v6: IpAddr = "2001:db8:1234:5678::1".parse().expect("an address");
    let v6_same: IpAddr = "2001:db8:1234:5678:dead:beef::2"
        .parse()
        .expect("an address");
    let v6_other: IpAddr = "2001:db8:1234:5679::1".parse().expect("an address");
    assert_eq!(address_bucket(Some(v6)), address_bucket(Some(v6_same)));
    assert_ne!(address_bucket(Some(v6)), address_bucket(Some(v6_other)));
    assert_eq!(address_bucket(None), "unknown");
    assert!(
        !address_bucket(Some(v4)).contains("203.0.113.7"),
        "the full address never appears in the bucket"
    );
}

#[test]
fn media_path_shape() {
    assert_eq!(
        sabr_media_path(SID, 137, 1_700, "init"),
        format!("/sabr/{SID}/137_1700/init")
    );
    assert_eq!(
        sabr_public_path(SID, 137, 1_700, "42"),
        format!("/proxy/sabr/{SID}/137_1700/42")
    );
}

#[test]
fn a_stream_end_names_its_kind_but_never_reqwest_text() {
    use sabr::SabrSessionError as Session;
    let url_text = "request: error sending request for url \
                    (https://rr1.googlevideo.com/videoplayback?sig=SECRETSIG&pot=SECRETPOT)";
    let detail = stream_end_detail(&StreamError::SessionFailed(Session::Transport(
        url_text.to_owned(),
    )))
    .expect("a failed session ends the stream");
    assert_eq!(detail, "session:transport, request", "the tag only");
    for leak in ["googlevideo", "SECRET", "?", "http"] {
        assert!(
            !detail.contains(leak),
            "{leak} must not reach the log: {detail}"
        );
    }

    let status = stream_end_detail(&StreamError::SessionFailed(Session::Transport(
        "http-status: server returned HTTP 403".to_owned(),
    )));
    assert_eq!(
        status.as_deref(),
        Some("session:transport, http-status: server returned HTTP 403"),
        "Renard's own words keep the status code"
    );

    let unknown = stream_end_detail(&StreamError::SessionFailed(Session::Transport(
        "something-new: https://example.invalid/?token=x".to_owned(),
    )));
    assert_eq!(
        unknown.as_deref(),
        Some("session:transport"),
        "an unknown tag logs the kind alone"
    );

    let server = stream_end_detail(&StreamError::SessionFailed(Session::Server {
        error_type: "sabr.malformed config <&>?x=1".to_owned(),
        code: 3,
    }));
    assert_eq!(
        server.as_deref(),
        Some("session:server, sabr.malformedconfigx1 3"),
        "a wire tag is cut to plain characters"
    );

    assert_eq!(
        stream_end_detail(&StreamError::Protected {
            status: 2,
            max_retries: 1
        })
        .as_deref(),
        Some("protected, status 2")
    );
    assert_eq!(
        stream_end_detail(&StreamError::SessionFailed(Session::Stalled)).as_deref(),
        Some("session:stalled")
    );
    for alive in [
        StreamError::NotFound,
        StreamError::Timeout,
        StreamError::InitUnavailable,
    ] {
        assert_eq!(
            stream_end_detail(&alive),
            None,
            "{alive:?} does not end the stream"
        );
    }
}

/// A source that names one mime type for every format.
struct NamedMime(&'static str);

impl SabrSegmentSource for NamedMime {
    fn get_init(
        &self,
        _format: &FormatId,
    ) -> Pin<Box<dyn Future<Output = Result<Bytes, StreamError>> + Send + '_>> {
        Box::pin(async { Err(StreamError::NotFound) })
    }

    fn get_segment(
        &self,
        _format: &FormatId,
        _sequence: i64,
    ) -> Pin<Box<dyn Future<Output = Result<Bytes, StreamError>> + Send + '_>> {
        Box::pin(async { Err(StreamError::NotFound) })
    }

    fn formats(&self) -> Vec<FormatDescription> {
        Vec::new()
    }

    fn mime_type(&self, _key: &FormatKey) -> Option<String> {
        Some(self.0.to_owned())
    }

    fn is_idle(&self, _idle_timeout: Duration, _now: tokio::time::Instant) -> bool {
        false
    }
}

/// The stream's mime type becomes the segment's `Content-Type` only when
/// it is a valid header value; anything else would fail the answer's
/// builder (security review 12-30), so it reads as the generic type.
#[test]
fn a_mime_type_that_is_no_header_value_is_not_sent() {
    assert_eq!(
        source_content_type(&NamedMime("video/mp4; codecs=\"avc1\""), 137, 1),
        "video/mp4; codecs=\"avc1\""
    );
    for bad in ["video/mp4\r\nSet-Cookie: x=1", "video/mp4\n", "audio/\u{0}"] {
        assert_eq!(
            source_content_type(&NamedMime(bad), 137, 1),
            "application/octet-stream",
            "{bad:?} is not sent"
        );
    }
    let response = bytes_response(
        &Method::GET,
        StatusCode::OK,
        &Bytes::from_static(b"x"),
        &source_content_type(&NamedMime("video/mp4\n"), 137, 1),
    );
    assert_eq!(response.status(), StatusCode::OK, "the answer builds");
}
