//! Live Twitch HLS. `GET /x/hls/twitch/{login}.m3u8` serves the channel's
//! usher master playlist with its variant URLs rewritten to
//! `GET /x/hls/twitch/{login}/{name}.m3u8`; that endpoint fetches one variant
//! playlist and rewrites every media URL (segments, parts and init maps) to
//! the `/proxy/twitch/` path, so the browser only ever talks to us.
//! Playlists that reference a host outside `ttvnw.net`/`jtvnw.net` (or over
//! http) are refused, never fetched. This is an internal endpoint, not part
//! of the Piped-compatible API.

use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::http::header;
use axum::response::Response;
use extractor::Extractor;
use proxy::{is_host_under, proxied_url_with_prefix};
use serde::Deserialize;
use url::Url;

use model::source::LivePlayback;

use crate::api_error::ApiError;
use crate::config::ApiState;
use crate::x_twitch::upstream_error;

const HLS_CONTENT_TYPE: &str = "application/vnd.apple.mpegurl";
/// Live playlists change every few seconds and rotate with the access
/// token, so nothing of them may be cached.
const LIVE_CACHE_CONTROL: &str = "private, no-store";
/// The only upstream host suffixes a Twitch playlist may point at.
const TWITCH_DOMAINS: [&str; 2] = ["ttvnw.net", "jtvnw.net"];

/// Whether `login` is a Twitch channel login (1-25 `[a-z0-9_]`, lower case).
pub(crate) fn is_valid_login(login: &str) -> bool {
    (1..=25).contains(&login.len())
        && login
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Whether `host` is equal to one of the two Twitch CDN suffixes or is a
/// subdomain of one.
pub fn is_twitch_host(host: &str) -> bool {
    TWITCH_DOMAINS
        .iter()
        .any(|domain| is_host_under(host, domain))
}

/// The GET /x/hls/twitch/{login}.m3u8 handler: the live channel's usher
/// master playlist with the variant URLs rewritten to our variant endpoint.
/// Offline and unknown channels get the same errors as /x/streams/twitch.
pub async fn twitch_master<E>(
    State(state): State<ApiState<E>>,
    Path(login): Path<String>,
    headers: axum::http::HeaderMap,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    // The route captures the whole last segment, so the ".m3u8" suffix the
    // step's URL scheme uses arrives inside it.
    let login = login
        .strip_suffix(".m3u8")
        .and_then(normalize_login)
        .ok_or_else(|| ApiError::invalid_request("invalid login"))?;
    let playback = viewer_playback(&state, &headers, &login)
        .await
        .map_err(upstream_error)?;
    Ok(playlist_response(rewrite_master(
        &playback,
        &state.public_url,
        state.hash_secret.as_deref(),
    )))
}

/// The query of the variant route: the upstream variant URL and its
/// signature.
#[derive(Deserialize)]
pub(crate) struct VariantQuery {
    u: String,
    qhash: Option<String>,
}

/// The GET /x/hls/twitch/{login}/{name}.m3u8 handler: one variant playlist
/// of the channel with every media URL rewritten to the media proxy. The
/// `u` query carries the upstream variant URL the master playlist referred
/// to; it is validated against the Twitch suffixes before anything is
/// fetched.
pub async fn twitch_variant<E>(
    State(state): State<ApiState<E>>,
    Path((login, name)): Path<(String, String)>,
    Query(query): Query<VariantQuery>,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let name = name
        .strip_suffix(".m3u8")
        .ok_or_else(|| ApiError::invalid_request("missing .m3u8 suffix"))?;
    let valid_name = !name.is_empty()
        && name.len() <= 40
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-'));
    if !valid_name {
        return Err(ApiError::invalid_request("invalid variant name"));
    }
    check_variant_signature(
        &login,
        &query.u,
        query.qhash.as_deref(),
        state.hash_secret.as_deref(),
    )?;
    let upstream = Url::parse(&query.u).map_err(|_| ApiError::invalid_request("bad variant"))?;
    check_twitch_https(&upstream)?;
    let body = state
        .twitch
        .fetch_manifest(upstream.as_str())
        .await
        .map_err(upstream_error)?;
    let rewritten = rewrite_variant(
        &body,
        &upstream,
        &state.public_url_proxy_base,
        state.hash_secret.as_deref(),
    )?;
    Ok(playlist_response(rewritten))
}

/// The live playback of `login` for this request: as the viewer's own
/// Twitch account when they stored a session token (ad-free viewing),
/// else anonymous — also when Twitch refuses their token.
async fn viewer_playback<E>(
    state: &ApiState<E>,
    headers: &axum::http::HeaderMap,
    login: &str,
) -> Result<LivePlayback, sources::SourceError>
where
    E: Extractor + Send + Sync + 'static,
{
    if state.twitch_sessions.enabled()
        && let Some(user) = crate::sabr_proxy::viewer_id(state, headers).await
        && let Some(token) = crate::twitch_sessions::viewer_twitch_token(state, user).await
    {
        match state.twitch.playback_as(login, Some(token.expose())).await {
            Err(sources::SourceError::Unavailable { reason })
                if reason == sources::SESSION_REJECTED => {}
            other => return other,
        }
    }
    state.twitch.playback(login).await
}

/// Lower-cases and validates a Twitch login from a path segment.
pub(crate) fn normalize_login(input: &str) -> Option<String> {
    let login = input.to_ascii_lowercase();
    is_valid_login(&login).then_some(login)
}

/// The 200 response of a Twitch playlist: the body as an HLS playlist that
/// must not be cached (it rotates with the access token).
pub(crate) fn playlist_response(body: String) -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, HLS_CONTENT_TYPE)
        .header(header::CACHE_CONTROL, LIVE_CACHE_CONTROL)
        .body(Body::from(body))
        .expect("static headers and a string body always build")
}

/// The path of our variant endpoint for one upstream variant URL, named
/// from its `quality` query parameter (sanitised) or by position. The full
/// upstream URL rides along as `u`; the variant endpoint re-checks it
/// against the Twitch suffixes before fetching anything. (It carries the
/// public web-player token percent-encoded: an anonymous, rotating token
/// that grants nothing, never a user credential.)
pub(crate) fn variant_path(
    public_url: &str,
    login: &str,
    url: &str,
    index: usize,
    secret: Option<&str>,
) -> String {
    let quality = Url::parse(url)
        .ok()
        .and_then(|url| {
            url.query_pairs()
                .find(|(key, _)| key == "quality")
                .map(|(_, value)| value.trim().to_ascii_lowercase())
        })
        .unwrap_or_default();
    let sanitized: String = quality
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        .collect();
    let name = if sanitized.is_empty() {
        format!("v{index}")
    } else {
        sanitized
    };
    let query = url::form_urlencoded::byte_serialize(url.as_bytes()).collect::<String>();
    let signature = secret
        .map(|secret| format!("&qhash={}", variant_signature(login, url, secret)))
        .unwrap_or_default();
    format!("{public_url}/x/hls/twitch/{login}/{name}.m3u8?u={query}{signature}")
}

/// The signature of a variant URL Renard wrote into a master playlist,
/// bound to the channel login (or `vod/{id}`) it was written for. The
/// variant routes fetch only signed URLs, so nobody can point them at a
/// playlist of their own (the VOD CDN is all of `*.cloudfront.net`).
fn variant_signature(scope: &str, url: &str, secret: &str) -> String {
    // The URL goes in encoded, so its own `&`/`=` stay inside one value.
    let encoded = url::form_urlencoded::byte_serialize(url.as_bytes()).collect::<String>();
    proxy::query_hash(
        &[("u".to_string(), encoded)],
        &format!("/x/hls/twitch/{scope}"),
        secret,
    )
}

/// Refuses a variant URL Renard did not sign for `scope` (when a hash
/// secret is configured; the server refuses to start without one).
pub(crate) fn check_variant_signature(
    scope: &str,
    url: &str,
    given: Option<&str>,
    secret: Option<&str>,
) -> Result<(), ApiError> {
    let Some(secret) = secret else {
        return Ok(());
    };
    if proxy::qhash_matches(given, &variant_signature(scope, url, secret)) {
        Ok(())
    } else {
        Err(ApiError::invalid_request("bad variant signature"))
    }
}

/// Rewrites a master playlist: every variant URL line and every `URI` of an
/// `#EXT-X-MEDIA` line becomes our variant endpoint URL (which carries the
/// upstream URL on as an opaque parameter); everything else is kept.
fn rewrite_master(playback: &LivePlayback, public_url: &str, secret: Option<&str>) -> String {
    let mut out = String::with_capacity(playback.master.len());
    let mut index = 0usize;
    for line in playback.master.lines() {
        let trimmed = line.trim();
        if let Some(uri) = media_uri(trimmed) {
            index += 1;
            let path = variant_path(public_url, &playback.login, uri, index, secret);
            out.push_str(&rewrite_line(trimmed, uri, &path));
            out.push('\n');
            continue;
        }
        if !trimmed.is_empty() && !trimmed.starts_with('#') {
            index += 1;
            let path = variant_path(public_url, &playback.login, trimmed, index, secret);
            out.push_str(&path);
            out.push('\n');
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// The URL inside a `URI="..."` attribute of the line, if the line has one.
pub(crate) fn media_uri(line: &str) -> Option<&str> {
    let start = line.find("URI=\"")? + "URI=\"".len();
    let end = line[start..].find('"')? + start;
    Some(&line[start..end])
}

/// Replaces the first occurrence of `url` in `line` with `new` (the URL
/// came from this very attribute position in the caller).
pub(crate) fn rewrite_line(line: &str, url: &str, new: &str) -> String {
    let start = line.find(url).unwrap_or(0);
    format!("{}{new}{}", &line[..start], &line[start + url.len()..])
}

/// Rejects upstream URLs that are not https under the Twitch domains.
fn check_twitch_https(url: &Url) -> Result<(), ApiError> {
    let allowed = url.scheme() == "https" && url.host_str().is_some_and(is_twitch_host);
    if allowed {
        Ok(())
    } else {
        Err(ApiError::invalid_request("not a Twitch CDN host"))
    }
}

/// Rewrites a variant playlist: every plain URL line and every `URI`
/// attribute resolves against the playlist URL and must end up an https URL
/// under the Twitch domains, or the whole playlist is refused. The result
/// points at `/proxy/twitch/...`.
fn rewrite_variant(
    body: &str,
    base: &Url,
    proxy_base: &str,
    hash_secret: Option<&str>,
) -> Result<String, ApiError> {
    let mut out = String::with_capacity(body.len());
    for line in body.lines() {
        let trimmed = line.trim();
        if let Some(uri) = media_uri(trimmed) {
            let proxied = proxied_media(uri, base, proxy_base, hash_secret)?;
            out.push_str(&rewrite_line(trimmed, uri, &proxied));
            out.push('\n');
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with('#') {
            out.push_str(line);
            out.push('\n');
            continue;
        }
        let proxied = proxied_media(trimmed, base, proxy_base, hash_secret)?;
        out.push_str(&proxied);
        out.push('\n');
    }
    Ok(out)
}

/// Resolves one playlist URL against the playlist base and builds its
/// proxied `/proxy/twitch/...` URL. A URL off the Twitch domains, or not
/// https, fails the whole playlist.
fn proxied_media(
    url: &str,
    base: &Url,
    proxy_base: &str,
    hash_secret: Option<&str>,
) -> Result<String, ApiError> {
    let resolved = base
        .join(url)
        .map_err(|_| ApiError::unavailable("bad media URL in playlist"))?;
    let refused = || ApiError::upstream("playlist references a disallowed host");
    check_twitch_https(&resolved).map_err(|_| refused())?;
    proxied_url_with_prefix(proxy_base, "/twitch", resolved.as_str(), hash_secret)
        .ok_or_else(refused)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playback(login: &str, master: &str) -> LivePlayback {
        LivePlayback {
            channel_id: "1".to_string(),
            login: login.to_string(),
            master_url: "https://usher.ttvnw.net/api/channel/hls/c.m3u8?sig=1&token=t".to_string(),
            master: master.to_string(),
            ..Default::default()
        }
    }

    const MASTER: &str = "#EXTM3U\n\
        #EXT-X-MEDIA:TYPE=AUDIO,NAME=\"a\",URI=\"https://usher.ttvnw.net/api/channel/hls/c.m3u8?quality=audio_only&sig=1\"\n\
        #EXT-X-STREAM-INF:BANDWIDTH=1000,RESOLUTION=1280x720\n\
        https://usher.ttvnw.net/api/channel/hls/c.m3u8?quality=720p60&sig=1\n\
        #EXT-X-STREAM-INF:BANDWIDTH=100,RESOLUTION=0x0\n\
        https://usher.ttvnw.net/api/channel/hls/c.m3u8?sig=1\n";

    #[test]
    fn master_rewrites_variant_lines_and_media_uris() {
        let rewritten = rewrite_master(&playback("chan", MASTER), "https://rp.example", None);
        assert!(
            rewritten.contains("https://rp.example/x/hls/twitch/chan/audio_only.m3u8?u=https%3A%2F%2Fusher.ttvnw.net%2F"),
            "the MEDIA URI points at our endpoint, carrying its upstream: {rewritten}"
        );
        assert!(
            rewritten.contains("https://rp.example/x/hls/twitch/chan/720p60.m3u8?u="),
            "the variant line points at our endpoint: {rewritten}"
        );
        assert!(
            rewritten.contains("https://rp.example/x/hls/twitch/chan/v3.m3u8"),
            "the label-less variant gets a positional name: {rewritten}"
        );
        assert!(
            rewritten.contains("#EXT-X-STREAM-INF:BANDWIDTH=1000"),
            "tags are kept: {rewritten}"
        );
        assert!(
            !rewritten.contains("sig=1"),
            "no upstream token leaks: {rewritten}"
        );
    }

    #[test]
    fn variant_rewrites_segments_and_maps_to_proxy() {
        let base = Url::parse("https://dlh.example.ttvnw.net/hls/c/index.m3u8?token=t&sig=s")
            .expect("base parses");
        let body = "#EXTM3U\n#EXT-X-TARGETDURATION:4\n\
            #EXT-X-MAP:URI=\"init-video-c0.mp4f0_0-init.mp4\"\n\
            part-0.m4s?x=1\n\
            https://prod-s3.example.ttvnw.net/hls/c/part-1.m4s?sig=9\n";
        let rewritten = rewrite_variant(body, &base, "https://rp.example/proxy", None).expect("ok");
        assert!(
            rewritten.contains(
                "https://rp.example/proxy/twitch/hls/c/init-video-c0.mp4f0_0-init.mp4?host="
            ),
            "the init map is proxied relative to the playlist: {rewritten}"
        );
        assert!(
            rewritten.contains("/proxy/twitch/hls/c/part-0.m4s?x=1&host="),
            "relative segments are proxied: {rewritten}"
        );
        assert!(
            rewritten
                .contains("/proxy/twitch/hls/c/part-1.m4s?sig=9&host=prod-s3.example.ttvnw.net"),
            "absolute segments are proxied with their query: {rewritten}"
        );
        assert!(
            !rewritten.contains("sig=s&host"),
            "the playlist's own token is not forwarded: {rewritten}"
        );
    }

    #[test]
    fn variant_refuses_hosts_outside_the_twitch_suffixes() {
        let base = Url::parse("https://dlh.example.ttvnw.net/hls/c/index.m3u8").expect("parses");
        let evil = "#EXTM3U\nseg.ts\nhttps://evil.com/seg.ts\n";
        assert!(
            rewrite_variant(evil, &base, "/proxy", None).is_err(),
            "a disallowed host fails the playlist"
        );
        let escaped = "#EXTM3U\nseg.ts\nhttps://evil-ttvnw.net/seg.ts\n";
        assert!(
            rewrite_variant(escaped, &base, "/proxy", None).is_err(),
            "lookalike suffixes are refused"
        );
        let good = "#EXTM3U\nseg.ts\n";
        assert!(
            rewrite_variant(good, &base, "/proxy", None).is_ok(),
            "relative URLs resolve under the base host"
        );
    }

    #[test]
    fn twitch_hosts_only_under_the_two_suffixes() {
        for host in [
            "usher.ttvnw.net",
            "dlh-nl-1-1.ttvnw.net",
            "production-hls-01.jtvnw.net",
            "jtvnw.net",
        ] {
            assert!(is_twitch_host(host), "{host} is allowed");
        }
        for host in ["evil.com", "evil-ttvnw.net", "ttvnw.net.evil.com"] {
            assert!(!is_twitch_host(host), "{host} is refused");
        }
    }

    #[test]
    fn variant_upstream_must_be_https_twitch() {
        let good = Url::parse("https://usher.ttvnw.net/api/channel/hls/c.m3u8").expect("parses");
        assert!(check_twitch_https(&good).is_ok());
        let http = Url::parse("http://usher.ttvnw.net/x.m3u8").expect("parses");
        assert!(check_twitch_https(&http).is_err(), "https only");
        let evil = Url::parse("https://evil.com/x.m3u8").expect("parses");
        assert!(check_twitch_https(&evil).is_err(), "allowlisted hosts only");
    }

    #[test]
    fn logins_validated() {
        assert!(is_valid_login("cool_chan"));
        assert!(is_valid_login("x"));
        assert!(!is_valid_login("Big_Chan"), "only lower case");
        assert!(!is_valid_login("way_too_long_channel_name_for_twitch"));
        assert!(!is_valid_login("bad-name"));
        assert!(!is_valid_login(""));
    }

    /// The variant routes fetch only URLs Renard wrote into a master: a
    /// made-up `u` (any `*.cloudfront.net` for VODs) is refused.
    #[test]
    fn variant_urls_are_signed_for_their_scope() {
        let upstream = "https://d3abc.cloudfront.net/v/720p/index.m3u8?a=1&b=2";
        let path = variant_path("https://rp.example", "vod/100", upstream, 1, Some("s3cret"));
        let url = Url::parse(&path).expect("parses");
        let pairs: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(pairs["u"], upstream);
        let qhash = pairs.get("qhash").map(String::as_str);
        assert!(check_variant_signature("vod/100", upstream, qhash, Some("s3cret")).is_ok());
        assert!(
            check_variant_signature("vod/101", upstream, qhash, Some("s3cret")).is_err(),
            "bound to its VOD"
        );
        let other = "https://evil.cloudfront.net/v/720p/index.m3u8";
        assert!(
            check_variant_signature("vod/100", other, qhash, Some("s3cret")).is_err(),
            "bound to its URL"
        );
        assert!(
            check_variant_signature("vod/100", upstream, None, Some("s3cret")).is_err(),
            "unsigned is refused"
        );
        assert!(
            check_variant_signature("vod/100", upstream, None, None).is_ok(),
            "no secret configured: nothing to check"
        );
        let unsigned = variant_path("https://rp.example", "chan", upstream, 1, None);
        assert!(!unsigned.contains("qhash="));
    }
}
