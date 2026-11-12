//! In-memory rate limiting of login and register attempts, per account
//! name and per public client address. Time is passed in by the caller so
//! the limiter never blocks and tests never sleep.

use std::collections::HashMap;
use std::convert::Infallible;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::extract::ConnectInfo;
use axum::extract::FromRequestParts;
use axum::http::request::Parts;

/// How long a burst of failures is remembered, in seconds.
pub const WINDOW_SECS: u64 = 900;
/// Failed logins per account name before the name is blocked.
pub const NAME_LIMIT: u32 = 10;
/// Failed logins per public client address before the address is blocked.
pub const ADDR_LIMIT: u32 = 100;
/// Register attempts per public client address before the address is blocked.
pub const REGISTER_ADDR_LIMIT: u32 = 20;
/// The most failure entries kept for all keys at once.
pub const MAX_KEYS: usize = 10_000;

/// The peer address of the request when the service was built with
/// connect info; `None` for requests whose peer is unknown.
#[derive(Debug, Clone, Copy)]
pub struct PeerAddr(pub Option<IpAddr>);

impl<S> FromRequestParts<S> for PeerAddr
where
    S: Send + Sync,
{
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let addr = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ConnectInfo(addr)| addr.ip());
        Ok(Self(addr))
    }
}

const SECONDS: u64 = 1;

/// Elapsed time between two instants, saturating to zero when the clock
/// moved backwards (`now` before `window_start`), so the window counts as
/// just started.
fn elapsed_since(window_start: Instant, now: Instant) -> Duration {
    now.checked_duration_since(window_start).unwrap_or_default()
}

/// One tracked key: failed attempts inside its current window.
#[derive(Debug)]
struct Entry {
    failures: u32,
    window_start: Instant,
}

/// The failed-login counter shared by every request of the process.
#[derive(Debug, Default)]
pub struct LoginLimiter {
    entries: Mutex<HashMap<String, Entry>>,
}

impl LoginLimiter {
    /// An empty limiter.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether the key may act now. `Ok` when the key has fewer than
    /// `limit` failures inside its current window (an expired window
    /// counts as zero); `Err(retry_after_secs)`, at least one second and
    /// rounded up, with the time left in the window otherwise.
    pub fn check(&self, key: &str, limit: u32, now: Instant) -> Result<(), u64> {
        let entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        match entries.get(key) {
            Some(entry)
                if elapsed_since(entry.window_start, now) < Duration::from_secs(WINDOW_SECS)
                    && entry.failures >= limit =>
            {
                let window_end = entry.window_start + Duration::from_secs(WINDOW_SECS);
                let left = window_end.checked_duration_since(now).unwrap_or_default();
                Err((left.as_secs().div_ceil(SECONDS)).max(SECONDS))
            }
            _ => Ok(()),
        }
    }

    /// Counts one failed attempt for the key, starting a new window when
    /// the key is absent or its window has expired. When the map already
    /// holds `MAX_KEYS` keys and the key is new, expired entries are
    /// dropped first; if it is still full, the entry with the oldest
    /// window start is evicted, so the map never exceeds `MAX_KEYS`.
    pub fn record_failure(&self, key: &str, now: Instant) {
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if entries.len() >= MAX_KEYS && !entries.contains_key(key) {
            entries.retain(|_, entry| {
                elapsed_since(entry.window_start, now) < Duration::from_secs(WINDOW_SECS)
            });
            if entries.len() >= MAX_KEYS {
                let oldest = entries
                    .iter()
                    .min_by_key(|(_, entry)| entry.window_start)
                    .map(|(name, _)| name.clone());
                if let Some(name) = oldest {
                    entries.remove(&name);
                }
            }
        }
        let entry = entries.entry(key.to_string()).or_insert(Entry {
            failures: 0,
            window_start: now,
        });
        if elapsed_since(entry.window_start, now) >= Duration::from_secs(WINDOW_SECS) {
            entry.failures = 0;
            entry.window_start = now;
        }
        entry.failures += 1;
    }

    /// Forgets every recorded failure of the key (e.g. after a login
    /// succeeded).
    pub fn clear(&self, key: &str) {
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        entries.remove(key);
    }

    /// The number of tracked keys (for the unit tests).
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        let entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        entries.len()
    }
}

/// The key of an account name: trimmed and lowercased, the name part
/// capped at 200 characters so a huge name cannot blow up the map.
pub fn name_key(name: &str) -> String {
    let name = name.trim().to_lowercase();
    let name = name.chars().take(200).collect::<String>();
    format!("name:{name}")
}

/// The key of a client address.
pub fn addr_key(ip: IpAddr) -> String {
    format!("addr:{ip}")
}

/// Whether a peer address is public: loopback, unspecified, private
/// (10/8, 172.16/12, 192.168/16), link-local and unique-local IPv6 are
/// not. Behind a reverse proxy every client shares the proxy's private
/// address, and an address limit there would lock out everybody, so the
/// address limits only apply to public peers.
pub fn is_public_addr(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4() {
                return is_public_v4(v4);
            }
            !v6.is_loopback()
                && !v6.is_unspecified()
                && !is_v6_link_local(v6)
                && !v6.is_unique_local()
        }
    }
}

/// Whether an IPv6 address is link-local: the fe80::/10 range.
fn is_v6_link_local(v6: Ipv6Addr) -> bool {
    let octets = v6.octets();
    octets[0] == 0xfe && octets[1] & 0xc0 == 0x80
}

/// Whether an IPv4 address is public: not loopback, unspecified,
/// link-local, private, or the 100.64.0.0/10 carrier-sharing range.
fn is_public_v4(v4: Ipv4Addr) -> bool {
    let octets = v4.octets();
    let first = octets[0];
    if first == 0 || first == 10 {
        return false;
    }
    if first == 127 {
        return false;
    }
    if first == 172 && (16..=31).contains(&octets[1]) {
        return false;
    }
    if first == 169 && octets[1] == 254 {
        return false;
    }
    if first == 192 && octets[1] == 168 {
        return false;
    }
    if first == 100 && (64..=127).contains(&octets[1]) {
        return false;
    }
    true
}

#[cfg(test)]
#[path = "login_limit_tests.rs"]
mod tests;
