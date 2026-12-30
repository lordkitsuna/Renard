//! Twitch VOD routes (internal, never Piped-compatible):
//! `GET /x/streams/twitch/vod/{id}` answers the VOD's metadata JSON with the
//! URL of our master playlist; `GET /x/hls/twitch/vod/{id}.m3u8` serves the
//! VOD's usher master with its variant URLs rewritten to
//! `GET /x/hls/twitch/vod/{id}/{name}.m3u8`; that endpoint fetches one
//! variant playlist and rewrites every media URL to the `/proxy/twitchvod/`
//! media proxy. Unlike live playlists a VOD playlist is complete and static
//! (`#EXT-X-ENDLIST`, `#EXT-X-PLAYLIST-TYPE:VOD`): both are kept verbatim,
//! only the URLs are rewritten. VOD media lives on rotating CloudFront hosts
//! under `cloudfront.net`; those, over https, are the only hosts these
//! routes accept.

use axum::extract::{Path, Query, State};
use axum::response::{Json, Response};
use extractor::Extractor;
use proxy::proxied_url_with_prefix;
use serde::Deserialize;
use serde_json::{Value, json};
use url::Url;

use crate::api_error::ApiError;
use crate::config::ApiState;
use crate::twitch_hls::{
    media_uri, normalize_login, playlist_response, rewrite_line, variant_path,
};
use crate::x_twitch::upstream_error;

/// The upstream host suffix VOD media is served from (subdomains only; the
/// zone itself hosts nothing).
const VOD_CDN_DOMAIN: &str = "cloudfront.net";
/// The only media file suffixes the VOD media proxy may fetch.
const VOD_MEDIA_SUFFIXES: [&str; 5] = ["ts", "m3u8", "aac", "mp4", "m4s"];
/// The proxy path prefix VOD media is served under.
const VOD_PROXY_PREFIX: &str = "/twitchvod";

/// Whether `host` is a CloudFront distribution host (`*.cloudfront.net`,
/// never the zone itself).
pub(crate) fn is_vod_cdn_host(host: &str) -> bool {
    proxy::is_host_under(host, VOD_CDN_DOMAIN) && !host.eq_ignore_ascii_case(VOD_CDN_DOMAIN)
}

/// Whether `url` is an https URL on a VOD CDN host.
fn check_vod_https(url: &Url) -> Result<(), ApiError> {
    let allowed = url.scheme() == "https" && url.host_str().is_some_and(is_vod_cdn_host);
    if allowed {
        Ok(())
    } else {
        Err(ApiError::invalid_request("not a Twitch VOD CDN host"))
    }
}

/// Whether the URL path ends in one of the media suffixes the proxy serves.
fn has_media_suffix(path: &str) -> bool {
    path.rfind('.').is_some_and(|at| {
        VOD_MEDIA_SUFFIXES.contains(&path[at + 1..].to_ascii_lowercase().as_str())
    })
}

/// A Twitch VOD id: a non-empty run of digits.
pub(crate) fn valid_vod_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 20 && id.bytes().all(|byte| byte.is_ascii_digit())
}

/// The GET /x/streams/twitch/vod/{id} handler: the VOD's metadata and the
/// URL of our rewritten master playlist. Only the metadata is fetched here
/// (one Twitch request); the playback token and usher playlist wait for the
/// master route, so a VOD the viewer may not play (subscriber-only) fails
/// only when playback starts. Unknown or deleted VODs give 404, Twitch
/// throttling gives 429, like the live routes.
pub async fn twitch_vod_info<E>(
    State(state): State<ApiState<E>>,
    Path(vod_id): Path<String>,
) -> Result<Json<Value>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    if !valid_vod_id(&vod_id) {
        return Err(ApiError::not_found("vod not found"));
    }
    let details = state
        .twitch
        .vod_details(&vod_id)
        .await
        .map_err(upstream_error)?;
    let muted: Vec<Value> = details
        .muted_segments
        .iter()
        .map(|segment| {
            json!({
                "startSeconds": segment.start_seconds,
                "lengthSeconds": segment.length_seconds,
            })
        })
        .collect();
    Ok(Json(json!({
        "service": "twitch",
        "id": vod_id,
        "title": details.title,
        "channel": details.channel_login,
        "lengthSeconds": details.length_seconds,
        "createdAt": details.created_at_ms,
        "expiresAt": details.expires_at_ms,
        "mutedSegments": muted,
        "hls": format!("{}/x/hls/twitch/vod/{vod_id}.m3u8", state.public_url),
    })))
}

/// The GET /x/hls/twitch/vod/{id}.m3u8 handler: the VOD's usher master
/// playlist with its variant URLs rewritten to our variant endpoint. Every
/// variant URL must be https on a VOD CDN host or the master is refused.
pub async fn twitch_vod_master<E>(
    State(state): State<ApiState<E>>,
    Path(vod): Path<String>,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    // Like the live route, the captured segment carries the ".m3u8" suffix.
    let vod_id = vod.strip_suffix(".m3u8").unwrap_or(&vod);
    if !valid_vod_id(vod_id) {
        return Err(ApiError::invalid_request("invalid vod id"));
    }
    let master_text = state
        .twitch
        .vod_master(vod_id)
        .await
        .map_err(upstream_error)?;
    let rewritten = rewrite_vod_master(
        &master_text,
        &state.public_url,
        vod_id,
        state.hash_secret.as_deref(),
    )?;
    Ok(playlist_response(rewritten))
}

/// The query of the VOD variant route: the upstream variant URL and its
/// signature.
#[derive(Deserialize)]
pub(crate) struct VodVariantQuery {
    u: String,
    qhash: Option<String>,
}

/// The GET /x/hls/twitch/vod/{id}/{name}.m3u8 handler: one VOD variant
/// playlist with every media URL rewritten to the VOD media proxy. The `u`
/// query carries the upstream variant URL the master referred to; it is
/// validated (https, CloudFront host, `.m3u8` path) before anything is
/// fetched.
pub async fn twitch_vod_variant<E>(
    State(state): State<ApiState<E>>,
    Path((vod_id, name)): Path<(String, String)>,
    Query(query): Query<VodVariantQuery>,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    if !valid_vod_id(&vod_id) {
        return Err(ApiError::invalid_request("invalid vod id"));
    }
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
    crate::twitch_hls::check_variant_signature(
        &format!("vod/{vod_id}"),
        &query.u,
        query.qhash.as_deref(),
        state.hash_secret.as_deref(),
    )?;
    let upstream = Url::parse(&query.u).map_err(|_| ApiError::invalid_request("bad variant"))?;
    check_vod_https(&upstream)?;
    if !upstream.path().ends_with(".m3u8") {
        return Err(ApiError::invalid_request("bad variant"));
    }
    let body = state
        .twitch
        .fetch_manifest(upstream.as_str())
        .await
        .map_err(upstream_error)?;
    let rewritten = rewrite_vod_variant(
        &body,
        &upstream,
        &state.public_url_proxy_base,
        state.hash_secret.as_deref(),
    )?;
    Ok(playlist_response(rewritten))
}

/// The query of the VOD list route: the opaque cursor of the next page.
#[derive(Deserialize)]
pub(crate) struct VodListQuery {
    cursor: Option<String>,
}

/// The GET /x/channels/twitch/{login}/videos?cursor= handler: one page of
/// the channel's VODs, newest first, with the opaque cursor for the next
/// page. Unknown logins give 404.
pub async fn twitch_vod_list<E>(
    State(state): State<ApiState<E>>,
    Path(login): Path<String>,
    Query(query): Query<VodListQuery>,
) -> Result<Json<Value>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let login =
        normalize_login(&login).ok_or_else(|| ApiError::not_found("invalid channel login"))?;
    let page = state
        .twitch
        .list_vods(&login, query.cursor.as_deref())
        .await
        .map_err(upstream_error)?;
    let items: Vec<Value> = page
        .items
        .iter()
        .map(|item| {
            json!({
                "id": item.id,
                "title": item.title,
                "createdAt": item.created_at_ms,
                "lengthSeconds": item.length_seconds,
                "viewCount": item.view_count,
                "thumbnail": item.thumbnail,
                // The template above, filled at three sizes and proxied
                // (media-server integration, 12-11), and when the VOD goes.
                "thumbnails": item.thumbnail.as_deref().map(|template| {
                    crate::twitch_art::vod_thumbnails(
                        template,
                        &state.public_url_proxy_base,
                        state.hash_secret.as_deref(),
                    )
                }).unwrap_or_default(),
                "expiresAt": item.created_at_ms.map(crate::TwitchSource::vod_expires_at),
                "game": item.game,
            })
        })
        .collect();
    Ok(Json(json!({
        "items": items,
        "nextCursor": page.next_cursor,
    })))
}

/// Rewrites a VOD master playlist: every variant URL line and every `URI`
/// attribute becomes our VOD variant endpoint (carrying the upstream URL as
/// `u`); every such upstream URL must be https on a VOD CDN host or the
/// whole master is refused. All other lines, tags included, are kept.
fn rewrite_vod_master(
    body: &str,
    public_url: &str,
    vod_id: &str,
    secret: Option<&str>,
) -> Result<String, ApiError> {
    let mut out = String::with_capacity(body.len());
    let mut index = 0usize;
    for line in body.lines() {
        let trimmed = line.trim();
        let uri = match media_uri(trimmed)
            .or_else(|| (!trimmed.is_empty() && !trimmed.starts_with('#')).then_some(trimmed))
        {
            Some(uri) => uri,
            None => {
                out.push_str(line);
                out.push('\n');
                continue;
            }
        };
        let allowed = Url::parse(uri)
            .ok()
            .is_some_and(|url| check_vod_https(&url).is_ok());
        if !allowed {
            return Err(ApiError::upstream("master references a disallowed host"));
        }
        index += 1;
        let path = variant_path(public_url, &format!("vod/{vod_id}"), uri, index, secret);
        let replacement = if media_uri(trimmed).is_some() {
            rewrite_line(trimmed, uri, &path)
        } else {
            path
        };
        out.push_str(&replacement);
        out.push('\n');
    }
    Ok(out)
}

/// Rewrites a VOD variant playlist: every plain URL line and every `URI`
/// attribute must resolve to an https VOD CDN URL with a served media
/// suffix, or the whole playlist is refused; the result points at
/// `/proxy/twitchvod/...`. All other lines are kept verbatim, so the VOD
/// tags (`#EXT-X-PLAYLIST-TYPE:VOD`, `#EXT-X-ENDLIST`) survive untouched.
fn rewrite_vod_variant(
    body: &str,
    base: &Url,
    proxy_base: &str,
    hash_secret: Option<&str>,
) -> Result<String, ApiError> {
    let mut out = String::with_capacity(body.len());
    for line in body.lines() {
        let trimmed = line.trim();
        if let Some(uri) = media_uri(trimmed) {
            let proxied = proxied_vod_media(uri, base, proxy_base, hash_secret)?;
            out.push_str(&rewrite_line(trimmed, uri, &proxied));
            out.push('\n');
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with('#') {
            out.push_str(line);
            out.push('\n');
            continue;
        }
        let proxied = proxied_vod_media(trimmed, base, proxy_base, hash_secret)?;
        out.push_str(&proxied);
        out.push('\n');
    }
    Ok(out)
}

/// Resolves one playlist URL against the playlist base and builds its
/// proxied `/proxy/twitchvod/...` URL.
fn proxied_vod_media(
    url: &str,
    base: &Url,
    proxy_base: &str,
    hash_secret: Option<&str>,
) -> Result<String, ApiError> {
    let resolved = base
        .join(url)
        .map_err(|_| ApiError::unavailable("bad media URL in playlist"))?;
    let refused = || ApiError::upstream("playlist references a disallowed host");
    check_vod_https(&resolved).map_err(|_| refused())?;
    if !has_media_suffix(resolved.path()) {
        return Err(refused());
    }
    proxied_url_with_prefix(proxy_base, VOD_PROXY_PREFIX, resolved.as_str(), hash_secret)
        .ok_or_else(refused)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::response::IntoResponse;

    const VOD_BASE: &str = "https://d3EXAMPLE.cloudfront.net/v/100/x/index-video-only.m3u8";

    #[test]
    fn cloudfront_hosts_only_as_subdomains() {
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
    fn only_served_media_suffixes_pass() {
        for path in ["/a/b.ts", "/a/b.m3u8", "/a/b.M4S", "/a/b.aac", "/a/b.mp4"] {
            assert!(has_media_suffix(path), "{path} is served");
        }
        for path in ["/a/b.exe", "/a/ts", "/a/b", "/a/"] {
            assert!(!has_media_suffix(path), "{path} is refused");
        }
    }

    #[test]
    fn vod_master_rewrites_variant_lines_and_keeps_tags() {
        let master = "#EXTM3U\n\
            #EXT-X-STREAM-INF:BANDWIDTH=6000000,RESOLUTION=1920x1080\n\
            https://d3EXAMPLE.cloudfront.net/v/100/x/index-video-only.m3u8?sig=1&token=t&quality=1080p\n\
            #EXT-X-STREAM-INF:BANDWIDTH=256000\n\
            https://d3EXAMPLE.cloudfront.net/v/100/x/index-video-audio-only.m3u8?quality=audio_only\n";
        let rewritten =
            rewrite_vod_master(master, "https://rp.example", "100", None).expect("rewrites");
        assert!(
            rewritten.contains(
                "https://rp.example/x/hls/twitch/vod/100/1080p.m3u8?u=https%3A%2F%2Fd3EXAMPLE"
            ),
            "the variant line points at our endpoint: {rewritten}"
        );
        assert!(
            rewritten.contains("/vod/100/audio_only.m3u8?u="),
            "the audio variant is rewritten too: {rewritten}"
        );
        assert!(
            rewritten.contains("#EXT-X-STREAM-INF:BANDWIDTH=6000000"),
            "tags kept"
        );
        assert!(
            !rewritten.contains("cloudfront.net?u="),
            "upstream URLs only as u="
        );
    }

    #[test]
    fn vod_master_refuses_hosts_off_the_cdn() {
        for master in [
            "#EXTM3U\nhttps://evil.example/v/x.m3u8\n",
            "#EXTM3U\nhttp://d3EXAMPLE.cloudfront.net/v/x.m3u8\n",
            "#EXTM3U\n#EXT-X-MEDIA:TYPE=AUDIO,URI=\"https://evil.example/a.m3u8\"\n",
        ] {
            let error = rewrite_vod_master(master, "https://rp.example", "100", None)
                .expect_err("the whole master is refused");
            assert_eq!(
                error.into_response().status(),
                axum::http::StatusCode::BAD_GATEWAY,
                "the master 502s"
            );
        }
    }

    #[test]
    fn vod_variant_keeps_vod_tags_and_proxies_segments() {
        let base = Url::parse(VOD_BASE).expect("a valid base");
        let variant = "#EXTM3U\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXT-X-TARGETDURATION:4\n\
            #EXTINF:4.000,\nfileSequence0.ts\n#EXTINF:4.000,\nfileSequence1.ts\n#EXT-X-ENDLIST\n";
        let rewritten = rewrite_vod_variant(variant, &base, "https://rp.example/proxy", None)
            .expect("rewrites");
        assert!(rewritten.contains("#EXT-X-PLAYLIST-TYPE:VOD"), "type kept");
        assert!(
            rewritten.trim_end().ends_with("#EXT-X-ENDLIST"),
            "ENDLIST kept"
        );
        assert!(
            rewritten.contains(
                "https://rp.example/proxy/twitchvod/v/100/x/fileSequence0.ts?host=d3example.cloudfront.net"
            ),
            "segments point at the proxy: {rewritten}"
        );
    }

    #[test]
    fn vod_variant_refuses_foreign_hosts_and_suffixes() {
        let base = Url::parse(VOD_BASE).expect("a valid base");
        let refused = rewrite_vod_variant(
            "https://evil.example/a.ts\n",
            &base,
            "https://p/proxy",
            None,
        )
        .expect_err("a foreign host is refused");
        assert_eq!(
            refused.into_response().status(),
            axum::http::StatusCode::BAD_GATEWAY,
            "a foreign host 502s"
        );
        let refused = rewrite_vod_variant("evil.example.exe\n", &base, "https://p/proxy", None)
            .expect_err("a wrong suffix is refused");
        assert_eq!(
            refused.into_response().status(),
            axum::http::StatusCode::BAD_GATEWAY,
            "a wrong suffix 502s"
        );
    }

    #[test]
    fn vod_ids_must_be_digits() {
        assert!(valid_vod_id("123456789"));
        for bad in ["", "abc", "12a4", "1".repeat(21).as_str()] {
            assert!(!valid_vod_id(bad), "{bad:?} is refused");
        }
    }
}
