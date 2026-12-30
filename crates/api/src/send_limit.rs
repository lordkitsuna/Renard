//! In-memory rate limiting of Twitch chat sends, per Renard user. Like
//! the login limiter, time is passed in by the caller, so the limiter
//! never blocks and tests never sleep. Successful sends count here (the
//! point is capping message volume, not failures).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The window each user's send budget is counted over, in seconds.
pub const SEND_WINDOW_SECS: u64 = 30;

/// Sends allowed per user per window.
pub const SEND_LIMIT: u32 = 20;

/// The most users tracked at once; over the cap, expired entries are
/// dropped and, if still full, the oldest window is evicted.
pub const MAX_KEYS: usize = 10_000;

const SECONDS: u64 = 1;

/// One tracked user: sends inside its current window.
#[derive(Debug)]
struct Entry {
    sends: u32,
    window_start: Instant,
}

/// The per-user send counter shared by every request of the process.
#[derive(Debug, Default)]
pub struct SendLimiter {
    entries: Mutex<HashMap<String, Entry>>,
}

impl SendLimiter {
    /// An empty limiter.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether the user may send now. `Ok` when the user has fewer than
    /// `SEND_LIMIT` sends inside the current window (an expired window
    /// counts as zero, restarting the count); `Err(retry_after_secs)`, at
    /// least one second and rounded up, otherwise.
    pub fn check(&self, key: &str, now: Instant) -> Result<(), u64> {
        let entries = self
            .entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Self::check_in(&entries, key, now)
    }

    /// Checks and counts one send under one lock: `Ok` when the send may
    /// go (it is then counted), `Err(retry_after_secs)` as in
    /// [`SendLimiter::check`] (nothing counted). Two sends at once can
    /// never both pass the last free slot.
    pub fn attempt(&self, key: &str, now: Instant) -> Result<(), u64> {
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Self::check_in(&entries, key, now)?;
        Self::record_in(&mut entries, key, now);
        Ok(())
    }

    fn check_in(entries: &HashMap<String, Entry>, key: &str, now: Instant) -> Result<(), u64> {
        match entries.get(key) {
            Some(entry)
                if entry
                    .window_start
                    .checked_add(Duration::from_secs(SEND_WINDOW_SECS))
                    .is_some_and(|end| end > now)
                    && entry.sends >= SEND_LIMIT =>
            {
                let window_end = entry.window_start + Duration::from_secs(SEND_WINDOW_SECS);
                let left = window_end.checked_duration_since(now).unwrap_or_default();
                // Rounded up: `as_secs` alone drops the part second.
                let secs = left.as_secs() + u64::from(left.subsec_nanos() > 0);
                Err(secs.max(SECONDS))
            }
            _ => Ok(()),
        }
    }

    /// Counts one accepted send, starting a new window when the key is
    /// absent or its window has expired. Keeps the map at most
    /// `MAX_KEYS` entries (evicting expired, then oldest, windows).
    pub fn record(&self, key: &str, now: Instant) {
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Self::record_in(&mut entries, key, now);
    }

    fn record_in(entries: &mut HashMap<String, Entry>, key: &str, now: Instant) {
        if entries.len() >= MAX_KEYS && !entries.contains_key(key) {
            entries.retain(|_, entry| !Self::expired(entry, now));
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
            sends: 0,
            window_start: now,
        });
        if Self::expired(entry, now) {
            entry.sends = 0;
            entry.window_start = now;
        }
        entry.sends += 1;
    }

    fn expired(entry: &Entry, now: Instant) -> bool {
        entry
            .window_start
            .checked_add(Duration::from_secs(SEND_WINDOW_SECS))
            .is_none_or(|end| end <= now)
    }

    /// The number of tracked users (for the unit tests).
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        let entries = self
            .entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        entries.len()
    }
}

#[cfg(test)]
#[path = "send_limit_tests.rs"]
mod tests;
