//! In-memory rate limiting of login and register attempts, per account
//! name and per public client address. Time is passed in by the caller so
//! the limiter never blocks and tests never sleep.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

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
        blocked(&entries, key, limit, now)
    }

    /// [`LoginLimiter::check`] and [`LoginLimiter::record_failure`] in one
    /// step (fix-login-limit): an allowed attempt is counted before the
    /// caller looks anything up, so attempts running in parallel cannot
    /// all pass the check before the first failure is recorded. A login
    /// that turns out right gives its count back with
    /// [`LoginLimiter::forgive`]. A blocked attempt is not counted.
    pub fn attempt(&self, key: &str, limit: u32, now: Instant) -> Result<(), u64> {
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        blocked(&entries, key, limit, now)?;
        count(&mut entries, key, now);
        Ok(())
    }

    /// Takes back one attempt that [`LoginLimiter::attempt`] counted at
    /// `counted_at`, unless its window has started over since.
    pub fn forgive(&self, key: &str, counted_at: Instant) {
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = entries.get_mut(key)
            && entry.window_start <= counted_at
        {
            entry.failures = entry.failures.saturating_sub(1);
        }
    }

    /// Counts one failed attempt for the key, starting a new window when
    /// the key is absent or its window has expired. When the map already
    /// holds `MAX_KEYS` keys and the key is new, expired entries are
    /// dropped first; if it is still full, the entry with the fewest
    /// failures (the oldest window start among those) is evicted, so the
    /// map never exceeds `MAX_KEYS`.
    pub fn record_failure(&self, key: &str, now: Instant) {
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        count(&mut entries, key, now);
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

/// `Err(retry_after_secs)` when `key` has `limit` failures inside its
/// current window; see [`LoginLimiter::check`].
fn blocked(
    entries: &HashMap<String, Entry>,
    key: &str,
    limit: u32,
    now: Instant,
) -> Result<(), u64> {
    match entries.get(key) {
        Some(entry)
            if elapsed_since(entry.window_start, now) < Duration::from_secs(WINDOW_SECS)
                && entry.failures >= limit =>
        {
            let window_end = entry.window_start + Duration::from_secs(WINDOW_SECS);
            let left = window_end.checked_duration_since(now).unwrap_or_default();
            // Rounded up: `as_secs` alone drops the part second.
            let secs = left.as_secs() + u64::from(left.subsec_nanos() > 0);
            Err(secs.max(SECONDS))
        }
        _ => Ok(()),
    }
}

/// Counts one attempt for `key`; see [`LoginLimiter::record_failure`].
fn count(entries: &mut HashMap<String, Entry>, key: &str, now: Instant) {
    if entries.len() >= MAX_KEYS && !entries.contains_key(key) {
        entries.retain(|_, entry| {
            elapsed_since(entry.window_start, now) < Duration::from_secs(WINDOW_SECS)
        });
        if entries.len() >= MAX_KEYS {
            // The fewest failures go first, then the oldest window
            // (sec-accounts): a flood of one-off keys must not push out
            // the entry of a name that is being guessed and is blocked.
            let oldest = entries
                .iter()
                .min_by_key(|(_, entry)| (entry.failures, entry.window_start))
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

/// The key of an account name: trimmed and lowercased, the name part
/// capped at 200 characters so a huge name cannot blow up the map.
pub fn name_key(name: &str) -> String {
    let name = name.trim().to_lowercase();
    let name = name.chars().take(200).collect::<String>();
    format!("name:{name}")
}

/// The key of a resolved client address: `addr:<address>` (an IPv6
/// client counts as its /64, see [`address_bucket`]); requests whose
/// client address cannot be resolved at all share the single "unknown"
/// bucket.
pub fn addr_key(client: Option<IpAddr>) -> String {
    client.map_or_else(
        || "unknown".to_string(),
        |ip| format!("addr:{}", address_bucket(ip)),
    )
}

/// The address a limit counts a client as: an IPv4 address (or an
/// IPv4-mapped IPv6 one) as itself, any other IPv6 address as its /64
/// network (sec-accounts). One subscriber usually holds a whole /64, so
/// counting single IPv6 addresses would hand a client an unlimited supply
/// of fresh buckets.
pub fn address_bucket(ip: IpAddr) -> String {
    match ip.to_canonical() {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => {
            let segments = v6.segments();
            format!(
                "{:x}:{:x}:{:x}:{:x}::/64",
                segments[0], segments[1], segments[2], segments[3]
            )
        }
    }
}

#[cfg(test)]
#[path = "login_limit_tests.rs"]
mod tests;
