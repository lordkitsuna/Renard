//! The `GET /twitchvod/{*rest}` VOD media route: Twitch VOD segments,
//! playlists and init maps, streamed through the proxy. VOD media moves to
//! rotating CloudFront hosts, so the two fixed Twitch CDN suffixes are no
//! protection; instead every URL here must carry a valid `qhash` over its
//! host, path and query pairs (signed with `hash_secret`, exactly like the
//! live `/twitch/` route). We only ever sign URLs we saw in a master or
//! variant playlist we fetched for that client, so a URL this route serves
//! always names a host that appeared upstream — a forged one cannot be
//! produced without the secret. On top of the signature the route accepts
//! only https, only `*.cloudfront.net` subdomains, only served media
//! suffixes, and it never follows a redirect.

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::header;
use axum::response::Response;
use url::Url;

use crate::host_match::is_host_under;
use crate::proxy_error::ProxyError;
use crate::query_hash::query_hash;
use crate::query_pairs::query_pairs;
use crate::response_headers::response_headers;
use crate::video_playback::{ProxyState, USER_AGENT};

/// The path prefix this family of URLs is served under.
const TWITCH_VOD_PREFIX: &str = "/twitchvod";
/// The upstream host suffix VOD media is served from; only subdomains
/// (distributions) are accepted, never the zone itself.
const VOD_CDN_DOMAIN: &str = "cloudfront.net";
/// The only media file suffixes this route fetches.
const VOD_MEDIA_SUFFIXES: [&str; 5] = [".ts", ".m3u8", ".aac", ".mp4", ".m4s"];

/// Whether `host` is a CloudFront distribution host (`*.cloudfront.net`).
fn is_vod_cdn_host(host: &str) -> bool {
    is_host_under(host, VOD_CDN_DOMAIN) && host != VOD_CDN_DOMAIN
}

/// Whether `path` ends in one of the served media suffixes.
fn has_media_suffix(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    VOD_MEDIA_SUFFIXES
        .iter()
        .any(|suffix| lower.ends_with(suffix))
}

/// Builds the upstream URL for one VOD media object from the request path
/// (already minus the `/twitchvod` prefix) and its query pairs. The `host`
/// pair must be a CloudFront distribution host, the path must carry a served
/// media suffix, and when a `hash_secret` is configured the `qhash` pair
/// must match the hash over the pairs, path and secret — the same scheme as
/// the shared `upstream_url`, so a wrong host, path or signature all fail
/// verification. Non-https upstreams cannot be built: the URL is assembled
/// with the `https` scheme.
pub(crate) fn vod_upstream_url(
    path: &str,
    query: &[(String, String)],
    hash_secret: Option<&str>,
) -> Result<Url, ProxyError> {
    let host = query
        .iter()
        .find_map(|(key, value)| (key == "host").then_some(value))
        .ok_or(ProxyError::MissingHost)?
        .to_ascii_lowercase();
    if host.is_empty()
        || !host
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-'))
    {
        return Err(ProxyError::HostNotAllowed(host));
    }
    if !is_vod_cdn_host(&host) {
        return Err(ProxyError::HostNotAllowed(host));
    }
    if !path.starts_with('/') || !has_media_suffix(path) {
        return Err(ProxyError::BadPath);
    }
    if let Some(secret) = hash_secret {
        let expected = query_hash(query, path, secret);
        let qhash = query
            .iter()
            .find_map(|(key, value)| (key == "qhash").then_some(value.as_str()));
        if !crate::query_hash::qhash_matches(qhash, &expected) {
            return Err(ProxyError::BadQueryHash);
        }
    }
    // The values are already percent-encoded from the client's query, so
    // they are joined verbatim (same contract as `upstream_url`).
    let query_string = query
        .iter()
        .filter(|(key, _)| !matches!(key.as_str(), "host" | "qhash" | "rewrite"))
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join("&");
    let full = if query_string.is_empty() {
        format!("https://{host}{path}")
    } else {
        format!("https://{host}{path}?{query_string}")
    };
    let url = Url::parse(&full)?;
    if url.host_str() != Some(host.as_str()) {
        return Err(ProxyError::HostNotAllowed(host));
    }
    Ok(url)
}

/// Fetches the VOD media object the rewritten playlist points at and streams
/// it back, translating the client `Range` header verbatim. Redirects are
/// refused outright rather than followed, so the verified host is also the
/// host the bytes came from.
pub async fn twitch_vod_media(
    State(state): State<ProxyState>,
    request: Request,
) -> Result<Response, ProxyError> {
    let uri = request.uri();
    let path = uri
        .path()
        .strip_prefix(TWITCH_VOD_PREFIX)
        .filter(|path| path.starts_with('/'))
        .ok_or(ProxyError::BadPath)?;
    let pairs = query_pairs(uri.query().unwrap_or(""));
    let url = vod_upstream_url(path, &pairs, state.config.hash_secret.as_deref())?;
    let mut upstream = state.client.get(url).header(header::USER_AGENT, USER_AGENT);
    if let Some(range) = request.headers().get(header::RANGE) {
        upstream = upstream.header(header::RANGE, range);
    }
    let upstream_response = upstream.send().await?;
    // The shared client's policy never follows a hop to a host outside the
    // configured allowlist, and `cloudfront.net` is not in it; whatever
    // 3xx arrives is refused outright rather than streamed.
    if upstream_response.status().is_redirection() {
        return Err(ProxyError::RedirectRefused);
    }
    let headers = upstream_response.headers().clone();
    let mut response = Response::builder()
        .status(upstream_response.status())
        .body(Body::from_stream(upstream_response.bytes_stream()))
        .expect("a built response is valid");
    *response.headers_mut() = response_headers(&headers, None);
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "test-secret";

    /// Builds the query pairs a rewritten URL carries for `path` on `host`,
    /// with a valid signature when `sign` is given.
    fn signed_pairs(host: &str, path: &str, sign: Option<&str>) -> Vec<(String, String)> {
        let mut pairs = vec![("sig".to_string(), "abc".to_string())];
        if sign.is_some() {
            pairs.push(("token".to_string(), "t%2F1".to_string()));
        }
        pairs.push(("host".to_string(), host.to_string()));
        if let Some(secret) = sign {
            let qhash = query_hash(&pairs, path, secret);
            pairs.push(("qhash".to_string(), qhash));
        }
        pairs
    }

    #[test]
    fn vod_hosts_only_under_cloudfront_subdomains() {
        for host in ["d3abc.cloudfront.net", "a.b.cloudfront.net"] {
            assert!(is_vod_cdn_host(host), "{host} is allowed");
        }
        for host in [
            "cloudfront.net",
            "evil.com",
            "evil-cloudfront.net",
            "cloudfront.net.evil.example",
            "usher.ttvnw.net",
        ] {
            assert!(!is_vod_cdn_host(host), "{host} is refused");
        }
    }

    #[test]
    fn vod_media_urls_only_take_served_suffixes() {
        for path in [
            "/v/x/a.ts",
            "/v/x/a.m3u8",
            "/v/x/a.M4S",
            "/v/x/a.aac",
            "/v/x/a.mp4",
        ] {
            assert!(has_media_suffix(path), "{path} is served");
        }
        for path in ["/v/x/a.exe", "/v/x/ts", "/v/x/a", "/a/"] {
            assert!(!has_media_suffix(path), "{path} is refused");
        }
    }

    #[test]
    fn vod_upstream_url_accepts_a_signed_cloudfront_media_url() {
        let url = vod_upstream_url(
            "/v/100/x/fileSequence0.ts",
            &signed_pairs(
                "d3abc.cloudfront.net",
                "/v/100/x/fileSequence0.ts",
                Some(SECRET),
            ),
            Some(SECRET),
        )
        .expect("a correctly signed allowed URL works");
        assert_eq!(url.scheme(), "https", "always https");
        assert_eq!(url.host_str(), Some("d3abc.cloudfront.net"));
        assert_eq!(url.path(), "/v/100/x/fileSequence0.ts");
        assert_eq!(
            url.query(),
            Some("sig=abc&token=t%2F1"),
            "sig/token ride along"
        );
    }

    #[test]
    fn vod_upstream_url_refuses_a_foreign_host_even_signed() {
        // A valid signature over an attacker-chosen host still fails: the
        // host must be a CloudFront distribution.
        let path = "/v/x/a.ts";
        let error = vod_upstream_url(
            path,
            &signed_pairs("evil.example", path, Some(SECRET)),
            Some(SECRET),
        )
        .expect_err("a signed foreign host is still refused");
        assert!(
            matches!(error, ProxyError::HostNotAllowed(_)),
            "got {error}"
        );
        let error = vod_upstream_url(
            path,
            &signed_pairs("cloudfront.net", path, Some(SECRET)),
            Some(SECRET),
        )
        .expect_err("the zone itself is refused");
        assert!(
            matches!(error, ProxyError::HostNotAllowed(_)),
            "got {error}"
        );
    }

    #[test]
    fn vod_upstream_url_refuses_wrong_suffixes() {
        let pairs = signed_pairs("d3abc.cloudfront.net", "/v/x/a.exe", Some(SECRET));
        let error = vod_upstream_url("/v/x/a.exe", &pairs, Some(SECRET))
            .expect_err("an unserved suffix is refused");
        assert!(matches!(error, ProxyError::BadPath), "got {error}");
    }

    #[test]
    fn vod_upstream_url_refuses_tampered_or_missing_signatures() {
        let path = "/v/x/a.ts";
        let mut pairs = signed_pairs("d3abc.cloudfront.net", path, Some(SECRET));
        // Swap the segment this URL names; the signature covers the path.
        for pair in pairs.iter_mut() {
            if pair.0 == "qhash" {
                pair.1 = "deadbeef".to_string();
            }
        }
        let error = vod_upstream_url(path, &pairs, Some(SECRET))
            .expect_err("a tampered signature is refused");
        assert!(matches!(error, ProxyError::BadQueryHash), "got {error}");
        // Unsigned requests are refused when a secret is configured.
        let unsigned = signed_pairs("d3abc.cloudfront.net", path, None);
        let error = vod_upstream_url(path, &unsigned, Some(SECRET))
            .expect_err("a missing signature is refused");
        assert!(matches!(error, ProxyError::BadQueryHash), "got {error}");
        // Tampering the signed host pair fails verification too.
        let mut pairs = signed_pairs("d3abc.cloudfront.net", path, Some(SECRET));
        for pair in pairs.iter_mut() {
            if pair.0 == "host" {
                pair.1 = "d3evil.cloudfront.net".to_string();
            }
        }
        let error =
            vod_upstream_url(path, &pairs, Some(SECRET)).expect_err("a swapped host is refused");
        assert!(matches!(error, ProxyError::BadQueryHash), "got {error}");
    }
}
