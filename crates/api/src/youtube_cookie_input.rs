//! Parsing and checking a user's pasted YouTube cookies (yt-auth-3): a
//! Netscape `cookies.txt` export or a raw `Cookie` header value, reduced
//! to one `Cookie` header string. Errors never contain a cookie value.

use std::collections::BTreeMap;
use std::fmt;

/// The largest accepted paste, in bytes (a full youtube.com export is a
/// few KiB).
pub const MAX_COOKIE_INPUT_BYTES: usize = 32 * 1024;

/// The cookie a SAPISIDHASH (web-client sign-in) is computed from.
const SAPISID: &str = "SAPISID";

/// The session cookies; at least one must be present.
const SESSION_COOKIES: [&str; 3] = ["SID", "__Secure-1PSID", "__Secure-3PSID"];

/// Why a paste was refused. The messages are shown to the user and never
/// include a cookie value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CookieInputError {
    /// Nothing was pasted.
    Empty,
    /// The paste is larger than [`MAX_COOKIE_INPUT_BYTES`].
    TooLarge,
    /// This line is neither a cookies.txt row nor `name=value` pairs.
    Malformed(usize),
    /// The sign-in cookies are missing (only their names are reported).
    MissingSignIn(String),
    /// The sign-in cookies are present but already expired.
    Expired,
}

impl fmt::Display for CookieInputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("Paste your YouTube cookies first."),
            Self::TooLarge => {
                f.write_str("That is too large for a YouTube cookie export (at most 32 KiB).")
            }
            Self::Malformed(line) => write!(
                f,
                "Line {line} is not a cookies.txt line or a name=value cookie."
            ),
            Self::MissingSignIn(names) => write!(
                f,
                "These sign-in cookies are missing: {names}. \
                 Export the cookies while signed in to YouTube."
            ),
            Self::Expired => {
                f.write_str("The sign-in cookies in this export have expired. Export them again.")
            }
        }
    }
}

impl std::error::Error for CookieInputError {}

/// Reduces a paste to one `Cookie` header value (`a=1; b=2`, later
/// duplicates win), keeping only `youtube.com` rows of a cookies.txt
/// export and skipping rows that expired before `now_unix`.
///
/// # Errors
/// See [`CookieInputError`].
pub fn normalize_cookie_input(input: &str, now_unix: i64) -> Result<String, CookieInputError> {
    if input.len() > MAX_COOKIE_INPUT_BYTES {
        return Err(CookieInputError::TooLarge);
    }
    let input = input.trim();
    if input.is_empty() {
        return Err(CookieInputError::Empty);
    }
    let mut cookies = BTreeMap::new();
    let mut expired = BTreeMap::new();
    if is_netscape(input) {
        parse_netscape(input, now_unix, &mut cookies, &mut expired)?;
    } else {
        parse_header(input, &mut cookies)?;
    }
    check_sign_in(&cookies, &expired)?;
    Ok(cookies
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<_>>()
        .join("; "))
}

fn is_netscape(input: &str) -> bool {
    input.starts_with("# Netscape")
        || input.starts_with("# HTTP Cookie File")
        || input.contains('\t')
}

fn parse_netscape(
    input: &str,
    now_unix: i64,
    cookies: &mut BTreeMap<String, String>,
    expired: &mut BTreeMap<String, ()>,
) -> Result<(), CookieInputError> {
    for (index, raw) in input.lines().enumerate() {
        let mut line = raw.trim_end_matches('\r');
        if let Some(rest) = line.strip_prefix("#HttpOnly_") {
            line = rest;
        } else if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        let [domain, _subdomains, _path, _secure, expiry, name, value] = fields[..] else {
            return Err(CookieInputError::Malformed(index + 1));
        };
        let domain = domain.trim_start_matches('.');
        if domain != "youtube.com" && !domain.ends_with(".youtube.com") {
            continue;
        }
        let Ok(expiry) = expiry.trim().parse::<i64>() else {
            return Err(CookieInputError::Malformed(index + 1));
        };
        if name.is_empty() || name.contains('=') || !fits_cookie_header(name) {
            return Err(CookieInputError::Malformed(index + 1));
        }
        if !fits_cookie_header(value) {
            return Err(CookieInputError::Malformed(index + 1));
        }
        if expiry > 0 && expiry < now_unix {
            expired.insert(name.to_owned(), ());
            continue;
        }
        cookies.insert(name.to_owned(), value.to_owned());
    }
    Ok(())
}

fn parse_header(
    input: &str,
    cookies: &mut BTreeMap<String, String>,
) -> Result<(), CookieInputError> {
    let input = input
        .strip_prefix("Cookie:")
        .or_else(|| input.strip_prefix("cookie:"))
        .unwrap_or(input);
    for (index, line) in input.lines().enumerate() {
        for pair in line.split(';') {
            let pair = pair.trim();
            if pair.is_empty() {
                continue;
            }
            let Some((name, value)) = pair.split_once('=') else {
                return Err(CookieInputError::Malformed(index + 1));
            };
            let name = name.trim();
            let value = value.trim();
            if name.is_empty()
                || name.contains(char::is_whitespace)
                || !fits_cookie_header(name)
                || !fits_cookie_header(value)
            {
                return Err(CookieInputError::Malformed(index + 1));
            }
            cookies.insert(name.to_owned(), value.to_owned());
        }
    }
    Ok(())
}

/// Whether `text` can stand in one pair of the stored `Cookie` header: no
/// control character (a line break would end the header the session
/// keeper and every signed-in request send) and no `;` (it would start
/// another pair).
fn fits_cookie_header(text: &str) -> bool {
    !text.chars().any(|c| c.is_control() || c == ';')
}

fn check_sign_in(
    cookies: &BTreeMap<String, String>,
    expired: &BTreeMap<String, ()>,
) -> Result<(), CookieInputError> {
    let has_sapisid = cookies.contains_key(SAPISID);
    let has_session = SESSION_COOKIES
        .iter()
        .any(|name| cookies.contains_key(*name));
    if has_sapisid && has_session {
        return Ok(());
    }
    let expired_sapisid = !has_sapisid && expired.contains_key(SAPISID);
    let expired_session = !has_session
        && SESSION_COOKIES
            .iter()
            .any(|name| expired.contains_key(*name));
    if (has_sapisid || expired_sapisid) && (has_session || expired_session) {
        return Err(CookieInputError::Expired);
    }
    let mut missing = Vec::new();
    if !has_sapisid {
        missing.push(SAPISID.to_owned());
    }
    if !has_session {
        missing.push(SESSION_COOKIES.join(" or "));
    }
    Err(CookieInputError::MissingSignIn(missing.join(", ")))
}

#[cfg(test)]
#[path = "youtube_cookie_input_tests.rs"]
mod tests;
