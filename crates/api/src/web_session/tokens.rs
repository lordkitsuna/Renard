//! The pure cookie, CSRF and request checks of the web UI routes.

use std::collections::HashMap;

use axum::http::{HeaderMap, header};

use super::session::{COOKIE_NAME, WebSession};
use crate::client_addr::{self, PeerAddr};

/// The per-session CSRF token: the hex of
/// `sha256("rustpiped-csrf-v1:" + session_token)`. The label keeps the
/// project's old name on purpose (rebrand-1): a new one would void the
/// CSRF token of every open form at the upgrade.
pub fn csrf_token(session_token: &str) -> String {
    let digest = auth::hash_token(&format!("rustpiped-csrf-v1:{session_token}"));
    hex_encode(&digest)
}

/// The lowercase hex of a byte slice.
fn hex_encode(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut hex = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        hex.push(DIGITS[usize::from(byte >> 4)] as char);
        hex.push(DIGITS[usize::from(byte & 0x0f)] as char);
    }
    hex
}

/// Whether `provided` matches the session's CSRF token, in constant time.
pub fn verify_csrf(session: &WebSession, provided: &str) -> bool {
    constant_time_eq(session.csrf.as_bytes(), provided.as_bytes())
}

/// The constant-time equality of two byte slices (same length first).
fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut difference = 0u8;
    for (a, b) in left.iter().zip(right.iter()) {
        difference |= a ^ b;
    }
    difference == 0
}

/// Whether a cookie value is exactly 64 lowercase hex characters.
pub fn is_valid_token(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(is_hex_digit)
}

/// Whether the request's `Cookie` header carries exactly one `rp_session`
/// value and it is a valid token; anything else is treated as signed out.
pub fn cookie_token(headers: &HeaderMap) -> Option<String> {
    let cookie = headers.get(header::COOKIE)?.to_str().ok()?;
    let mut occurrences = 0;
    let mut token: Option<&str> = None;
    for part in cookie.split(';') {
        let Some((name, value)) = part.trim().split_once('=') else {
            continue;
        };
        if name == COOKIE_NAME {
            occurrences += 1;
            token = Some(value.trim());
        }
    }
    let token = token?;
    if occurrences != 1 || !is_valid_token(token) {
        return None;
    }
    Some(token.to_string())
}

/// The `Set-Cookie` attribute string of the session cookie; `Secure` is
/// added only when the request arrived over https through a trusted
/// proxy (see [`is_https_request`]).
///
/// `Path=/`: the web player's own requests (`/streams/…`, `/x/dash/…`,
/// `/proxy/sabr/…`) must carry it, or a signed-in viewer plays as a guest
/// and never through their kept YouTube session. Every state-changing
/// route outside `/ui` authenticates by bearer token only, and nginx
/// caches nothing the cookie could personalize.
pub fn cookie_attributes(ttl_secs: i64, secure: bool) -> String {
    let mut attributes = format!("HttpOnly; SameSite=Lax; Path=/; Max-Age={}", ttl_secs);
    if secure {
        attributes.push_str("; Secure");
    }
    attributes
}

/// A `Set-Cookie` value that expires the session cookie of the old
/// `Path=/ui` scope. A browser holding it next to the `Path=/` cookie
/// sends both to `/ui`, and [`cookie_token`] rejects two.
pub fn legacy_cookie_clear(secure: bool) -> String {
    let mut cookie = format!(
        "{}=; HttpOnly; SameSite=Lax; Path=/ui; Max-Age=0",
        COOKIE_NAME
    );
    if secure {
        cookie.push_str("; Secure");
    }
    cookie
}

/// Whether the peer is a trusted local proxy under the instance's
/// settings: the unix socket and loopback always are; the
/// `trust_forwarded_for` setting adds non-loopback TCP peers. The rule
/// itself lives only in [`client_addr::resolve`].
fn trusted_peer(peer: PeerAddr, trust_extra: bool) -> bool {
    client_addr::resolve(peer.0, &HeaderMap::new(), trust_extra).via_proxy
}

/// Whether the request arrived over https: `X-Forwarded-Proto: https`
/// from a trusted local proxy only.
pub fn is_https_request(headers: &HeaderMap, peer: PeerAddr, trust_extra: bool) -> bool {
    let forwarded = headers
        .get("x-forwarded-proto")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.eq_ignore_ascii_case("https"));
    forwarded && trusted_peer(peer, trust_extra)
}

/// The host the request is seen under: `X-Forwarded-Host` when the peer
/// is a trusted local proxy, else the `Host` header.
fn request_host(headers: &HeaderMap, peer: PeerAddr, trust_extra: bool) -> Option<String> {
    if let Some(host) = forwarded_host(headers, peer, trust_extra) {
        return Some(host);
    }
    let host = headers.get(header::HOST)?.to_str().ok()?.trim();
    if host.is_empty() {
        None
    } else {
        Some(host.to_string())
    }
}

/// The first entry of the `X-Forwarded-Host` header, trusted only from a
/// trusted local proxy.
fn forwarded_host(headers: &HeaderMap, peer: PeerAddr, trust_extra: bool) -> Option<String> {
    headers
        .get("x-forwarded-host")
        .filter(|_| trusted_peer(peer, trust_extra))?
        .to_str()
        .ok()?
        .split(',')
        .map(str::trim)
        .find(|entry| !entry.is_empty())
        .map(str::to_owned)
}

/// Whether the request's `Origin` (or `Referer` when there is no Origin)
/// carries the request host: scheme+host[:port] equal, case-insensitively.
pub fn request_origin_ok(headers: &HeaderMap, peer: PeerAddr, trust_extra: bool) -> bool {
    let Some(host) = request_host(headers, peer, trust_extra) else {
        return false;
    };
    let Some(value) = headers
        .get(header::ORIGIN)
        .or_else(|| headers.get(header::REFERER))
        .and_then(|value| value.to_str().ok())
    else {
        return false;
    };
    let Some((scheme, authority)) = split_origin(value) else {
        return false;
    };
    let web_scheme = scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https");
    web_scheme && authority.eq_ignore_ascii_case(&host)
}

/// `scheme://authority[/path]` into its scheme and authority (host and
/// optional port); `None` without a scheme, an empty scheme or authority,
/// or an opaque origin like `null`.
fn split_origin(value: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = value.split_once("://")?;
    if scheme.is_empty() {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?.trim();
    if authority.is_empty() {
        return None;
    }
    Some((scheme, authority))
}

/// The `next` value to redirect to after login: only a path starting with
/// `/ui/` that contains no `//`, backslash, `:`, control character, or
/// `..`; anything else redirects to `/ui/`.
pub fn sanitize_next(next: &str) -> &str {
    let safe = next.starts_with("/ui/")
        && !next.contains("//")
        && !next.contains('\\')
        && !next.contains(':')
        && !next.contains("..")
        && next.chars().all(|c| !c.is_control());
    if safe { next } else { "/ui/" }
}

/// The fields of an `application/x-www-form-urlencoded` body: `&`-separated
/// `name=value` pairs, percent-escaped and with `+` as a space.
pub fn parse_form(body: &str) -> HashMap<String, String> {
    let mut fields = HashMap::new();
    for pair in body.split('&') {
        let Some((name, value)) = pair.split_once('=') else {
            continue;
        };
        fields.insert(percent_decode(name), percent_decode(value));
    }
    fields
}

/// Every value of the repeated field `name` in an urlencoded form body
/// (checkbox lists), in body order.
pub fn parse_form_values(body: &str, name: &str) -> Vec<String> {
    body.split('&')
        .filter_map(|pair| pair.split_once('='))
        .filter(|(key, _)| percent_decode(key) == name)
        .map(|(_, value)| percent_decode(value))
        .collect()
}

/// Percent-decode one field (name or value): `+` becomes a space, a broken
/// escape keeps its bytes, and the result is UTF-8-lossy.
fn percent_decode(field: &str) -> String {
    let bytes = field.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len()
                && is_hex_digit(bytes[index + 1].to_ascii_lowercase())
                && is_hex_digit(bytes[index + 2].to_ascii_lowercase()) =>
            {
                let high = bytes[index + 1].to_ascii_lowercase();
                let low = bytes[index + 2].to_ascii_lowercase();
                decoded.push(hex_value(high) * 16 + hex_value(low));
                index += 3;
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

/// Whether the byte is a lowercase hex digit.
fn is_hex_digit(byte: u8) -> bool {
    matches!(byte, b'0'..=b'9' | b'a'..=b'f')
}

/// The value of a lowercase hex digit; non-digits map to zero.
fn hex_value(byte: u8) -> u8 {
    match byte {
        b'0'..=b'9' => byte - b'0',
        b'a'..=b'f' => byte - b'a' + 10,
        _ => 0,
    }
}
