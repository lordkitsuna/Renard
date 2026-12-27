//! A pause for an account YouTube is refusing (fix-account-pause, 12-27).
//!
//! YouTube can refuse every player request of one signed-in account (from
//! this server's address) with a bare "Video unavailable", while the
//! account's cookies stay valid and the keeper renews them. Each further
//! signed-in request then only repeats the refusal, and may prolong it.
//! When one account's signed-in fetches meet that answer on
//! [`VIDEOS_TO_PAUSE`] different videos within [`WINDOW`], its signed-in
//! requests pause for [`PAUSE`]: the viewer is served as a guest until
//! then. A signed-in success clears the account's record.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use extractor::{ExtractError, UnavailableKind};
use uuid::Uuid;

/// How long refusals of different videos count together.
pub const WINDOW: Duration = Duration::from_secs(10 * 60);
/// How many different refused videos within [`WINDOW`] pause the account.
pub const VIDEOS_TO_PAUSE: usize = 2;
/// How long a paused account makes no signed-in request.
pub const PAUSE: Duration = Duration::from_secs(10 * 60);

/// Whether a signed-in fetch's error is the bare refusal this pause is
/// about: "Video unavailable" (or "This content isn't available") with no
/// reason YouTube names (not private, removed, a wall or a refusal of the
/// address).
#[must_use]
pub fn is_account_refusal(error: &ExtractError) -> bool {
    let ExtractError::Unavailable { reason, .. } = error else {
        return false;
    };
    let reason = reason.to_lowercase();
    error.unavailable_kind() == Some(UnavailableKind::Other)
        && !error.is_login_wall()
        && (reason.contains("unavailable") || reason.contains("isn't available"))
}

/// One account's recent refusals.
#[derive(Debug, Default)]
struct Record {
    /// The refused videos and when, oldest first.
    videos: Vec<(String, Instant)>,
    /// Paused until then.
    until: Option<Instant>,
}

/// The refusals per account (user id).
#[derive(Debug, Default)]
pub struct AccountRefusals {
    records: Mutex<HashMap<Uuid, Record>>,
}

impl AccountRefusals {
    /// Notes that `user`'s signed-in fetch of `video` met the refusal at
    /// `now`. Returns the end of a pause this note started.
    pub fn note_refused(&self, user: Uuid, video: &str, now: Instant) -> Option<Instant> {
        // Poisoned: a panic mid-update; without the record nothing pauses.
        let mut records = self.records.lock().ok()?;
        let record = records.entry(user).or_default();
        if record.until.is_some_and(|until| now < until) {
            return None;
        }
        record
            .videos
            .retain(|(seen, at)| seen != video && now.duration_since(*at) < WINDOW);
        record.videos.push((video.to_owned(), now));
        if record.videos.len() < VIDEOS_TO_PAUSE {
            return None;
        }
        let until = now + PAUSE;
        record.until = Some(until);
        record.videos.clear();
        Some(until)
    }

    /// Forgets `user`'s refusals after a signed-in fetch succeeded.
    pub fn note_success(&self, user: Uuid) {
        if let Ok(mut records) = self.records.lock() {
            records.remove(&user);
        }
    }

    /// Whether `user`'s signed-in requests are paused at `now`.
    #[must_use]
    pub fn paused(&self, user: Uuid, now: Instant) -> bool {
        let Ok(mut records) = self.records.lock() else {
            return false;
        };
        let Some(record) = records.get_mut(&user) else {
            return false;
        };
        match record.until {
            Some(until) if now < until => true,
            Some(_) => {
                record.until = None;
                false
            }
            None => false,
        }
    }
}

#[cfg(test)]
#[path = "account_refusal_tests.rs"]
mod account_refusal_tests;
