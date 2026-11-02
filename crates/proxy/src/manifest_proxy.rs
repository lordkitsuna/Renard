//! The `GET /api/manifest/{*rest}` handler and HLS/DASH manifest rewriting.

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::header;
use axum::response::Response;
use url::Url;

use crate::host_match::is_host_under;
use crate::localize_url::localize_url;
use crate::proxy_error::ProxyError;
use crate::query_pairs::query_pairs;
use crate::response_headers::response_headers;
use crate::upstream_url::upstream_url;
use crate::video_playback::{ProxyState, USER_AGENT};

/// Fetches the manifest the client points at and rewrites its media URLs to
/// proxy-relative paths, based on the upstream content type.
pub async fn manifest_proxy(
    State(state): State<ProxyState>,
    request: Request,
) -> Result<Response, ProxyError> {
    let uri = request.uri();
    let pairs = query_pairs(uri.query().unwrap_or(""));
    let rewrite = should_rewrite(&pairs);
    let url = upstream_url(uri.path(), &pairs, &state.config)?;
    let host = url.host_str().unwrap_or("");
    if !is_manifest_host(host) {
        return Err(ProxyError::HostNotAllowed(host.to_string()));
    }
    let upstream_response = state
        .client
        .get(url.clone())
        .header(header::USER_AGENT, USER_AGENT)
        .send()
        .await?;
    let status = upstream_response.status();
    let content_type = upstream_response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .unwrap_or("")
        .trim()
        .to_string();
    let upstream_headers = upstream_response.headers().clone();
    let body = upstream_response.text().await?;
    let allowed = &state.config.allowed_domains;
    let rewritten = if rewrite
        && matches!(
            content_type.as_str(),
            "application/x-mpegurl" | "application/vnd.apple.mpegurl"
        ) {
        rewrite_hls(&body, &url, allowed)
    } else if rewrite
        && matches!(
            content_type.as_str(),
            "video/vnd.mpeg.dash.mpd" | "application/dash+xml"
        )
    {
        rewrite_dash(&body, &url, allowed)
    } else {
        body
    };
    let mut response = Response::builder()
        .status(status)
        .body(Body::from(rewritten))
        .expect("a built response is valid");
    let mut headers = response_headers(&upstream_headers, None);
    // The body length changed with the rewriting, so drop the upstream value.
    if rewrite {
        headers.remove(header::CONTENT_LENGTH);
    }
    *response.headers_mut() = headers;
    Ok(response)
}

/// Whether to rewrite the manifest: piped-proxy does so unless the client
/// passed `rewrite=false` exactly (main.rs:365).
fn should_rewrite(pairs: &[(String, String)]) -> bool {
    pairs
        .iter()
        .find(|(key, _)| key == "rewrite")
        .map(|(_, value)| value != "false")
        .unwrap_or(true)
}

/// Whether `host` may serve manifests: `googlevideo.com` or `youtube.com`, or
/// a subdomain of either.
fn is_manifest_host(host: &str) -> bool {
    is_host_under(host, "googlevideo.com") || is_host_under(host, "youtube.com")
}

/// Rewrites an HLS (m3u8) playlist: plain URL lines and `URI="..."`
/// attributes in `#EXT` tags, as piped-proxy does (main.rs:574-597). Comment
/// lines and unresolvable URLs are kept verbatim.
pub(crate) fn rewrite_hls(body: &str, base: &Url, allowed: &[String]) -> String {
    let lines: Vec<String> = body
        .lines()
        .map(|line| {
            if let Some(rewritten) = rewrite_uri(line, base, allowed) {
                return rewritten;
            }
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                line.to_string()
            } else {
                localize_url(trimmed, base, allowed).unwrap_or_else(|| line.to_string())
            }
        })
        .collect();
    let mut rewritten = lines.join("\n");
    if body.ends_with('\n') {
        rewritten.push('\n');
    }
    rewritten
}

/// Rewrites the `<BaseURL>` elements of a DASH MPD, as piped-proxy does
/// (main.rs:599-610): only `https://` URLs, XML-escaped.
pub(crate) fn rewrite_dash(body: &str, base: &Url, allowed: &[String]) -> String {
    const OPEN: &str = "<BaseURL>";
    const CLOSE: &str = "</BaseURL>";
    let mut rewritten = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(start) = rest.find(OPEN) {
        let before = &rest[..start];
        let after_open = &rest[start + OPEN.len()..];
        match after_open.find(CLOSE) {
            Some(end) => {
                let url = &after_open[..end];
                let replacement = localize_url(url, base, allowed)
                    .filter(|_| url.starts_with("https://"))
                    .map(|localized| escape_xml(&localized));
                rewritten.push_str(before);
                rewritten.push_str(OPEN);
                rewritten.push_str(replacement.as_deref().unwrap_or(url));
                rewritten.push_str(CLOSE);
                rest = &after_open[end + CLOSE.len()..];
            }
            None => {
                rewritten.push_str(rest);
                rest = "";
            }
        }
    }
    rewritten.push_str(rest);
    rewritten
}

/// Rewrites the URL of a `URI="https://..."` attribute, if the line has one.
fn rewrite_uri(line: &str, base: &Url, allowed: &[String]) -> Option<String> {
    let start = line.find("URI=\"")? + "URI=\"".len();
    let end = line[start..].find('"')? + start;
    let url = &line[start..end];
    if !url.starts_with("https://") {
        return None;
    }
    let localized = localize_url(url, base, allowed)?;
    Some(format!("{}{}{}", &line[..start], localized, &line[end..]))
}

/// XML-escapes the five predefined entities, as piped-proxy does
/// (utils.rs:77-93).
fn escape_xml(raw: &str) -> String {
    let mut escaped = String::with_capacity(raw.len());
    for c in raw.chars() {
        match c {
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '&' => escaped.push_str("&amp;"),
            '\'' => escaped.push_str("&apos;"),
            '"' => escaped.push_str("&quot;"),
            _ => escaped.push(c),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allowed() -> Vec<String> {
        vec!["googlevideo.com".to_string()]
    }

    fn base() -> Url {
        Url::parse("https://rr1---sn.googlevideo.com/videoplayback?e=1&pl=12").expect("base parses")
    }

    #[test]
    fn rewrites_url_lines_uri_attributes_and_relative_segments() {
        let body = "#EXTM3U\n\
                    #EXT-X-STREAM-INF:BANDWIDTH=1280000\n\
                    https://rr2---sn.googlevideo.com/playlist.m3u8?e=1&ip=0.0.0.0\n\
                    #EXT-X-MEDIA:TYPE=AUDIO,NAME=\"a\",URI=\"https://rr2---sn.googlevideo.com/audio.m3u8?e=1\"\n\
                    #EXT-X-VERSION:3\n\
                    seg-1.mp4?part=0\n";
        let rewritten = rewrite_hls(body, &base(), &allowed());
        assert_eq!(
            rewritten,
            "#EXTM3U\n\
             #EXT-X-STREAM-INF:BANDWIDTH=1280000\n\
             /playlist.m3u8?e=1&ip=0.0.0.0&host=rr2---sn.googlevideo.com\n\
             #EXT-X-MEDIA:TYPE=AUDIO,NAME=\"a\",URI=\"/audio.m3u8?e=1&host=rr2---sn.googlevideo.com\"\n\
             #EXT-X-VERSION:3\n\
             /seg-1.mp4?part=0&host=rr1---sn.googlevideo.com\n"
        );
    }

    #[test]
    fn keeps_disallowed_urls_unchanged() {
        let body = "#EXTM3U\nhttps://evil.com/x.m3u8\n";
        let rewritten = rewrite_hls(body, &base(), &allowed());
        assert_eq!(rewritten, body);
    }

    #[test]
    fn rewrites_dash_base_url_and_escapes() {
        let body = "<MPD><BaseURL>https://rr2---sn.googlevideo.com/seg?e=1</BaseURL><Representation/></MPD>\n";
        let rewritten = rewrite_dash(body, &base(), &allowed());
        assert_eq!(
            rewritten,
            "<MPD><BaseURL>/seg?e=1&amp;host=rr2---sn.googlevideo.com</BaseURL><Representation/></MPD>\n"
        );
    }

    #[test]
    fn dash_base_url_without_https_is_kept() {
        let body = "<MPD><BaseURL>seg.mp4?e=1</BaseURL></MPD>\n";
        let rewritten = rewrite_dash(body, &base(), &allowed());
        assert_eq!(rewritten, body);
    }

    fn pairs(rewrite: &[(&str, &str)]) -> Vec<(String, String)> {
        rewrite
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect()
    }

    #[test]
    fn rewrites_unless_disabled_with_rewrite_false() {
        assert!(should_rewrite(&pairs(&[])), "default rewrites");
        assert!(
            should_rewrite(&pairs(&[("rewrite", "true")])),
            "rewrite=true rewrites"
        );
        assert!(
            should_rewrite(&pairs(&[("rewrite", "False")])),
            "the off value is exactly \"false\""
        );
        assert!(
            !should_rewrite(&pairs(&[("rewrite", "false")])),
            "rewrite=false disables rewriting"
        );
        assert!(
            should_rewrite(&pairs(&[("rewrite", "true"), ("rewrite", "false")])),
            "the first rewrite pair wins"
        );
    }

    #[test]
    fn manifest_hosts() {
        for host in [
            "googlevideo.com",
            "rr1---sn.googlevideo.com",
            "youtube.com",
            "rr1---sn.youtube.com",
        ] {
            assert!(is_manifest_host(host), "{host} is a manifest host");
        }
        for host in [
            "ytimg.com",
            "i.ytimg.com",
            "googlevideo.com.evil.com",
            "youtube.com.evil.com",
            "googlevideo.org",
        ] {
            assert!(!is_manifest_host(host), "{host} is not a manifest host");
        }
    }
}
