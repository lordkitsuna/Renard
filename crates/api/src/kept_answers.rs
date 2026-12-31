//! Signed-in player answers kept for a resume (fix-resume-refetch).
//!
//! A browser asks YouTube for a video once and keeps playing from that
//! answer through a pause. Renard drops an idle SABR stream after two
//! minutes, so after a pause the player loaded the manifest again and
//! Renard asked YouTube for the same video again, as the same account.
//! YouTube answered that second request "Video unavailable" (live,
//! 2026-12-31: two videos, after a 34-minute and a four-minute pause;
//! first requests for other videos kept working), and the guest
//! fallback's links died after a minute.
//!
//! A signed-in answer is kept here per (viewer, video) while its links
//! live, and a later manifest or streams request of the same viewer for
//! the same video is answered from it without a request to YouTube.
//!
//! The answer was fetched with the viewer's own session, so it is theirs
//! alone: an entry is never read for anyone else.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use model::streams::Streams;
use uuid::Uuid;

/// The longest an answer is reused, however long its links live (they
/// live about 6 h): long enough for a paused film, short enough that the
/// session's tokens are still fresh.
pub const MAX_AGE: Duration = Duration::from_secs(3 * 60 * 60);
/// How long the answer's links must still live to be reused: time to
/// start playing and buffer (the same margin as the streams cache).
pub const LINK_MARGIN_SECS: u64 = 10 * 60;
/// The most answers kept at once; the oldest goes first.
pub const MAX_ENTRIES: usize = 64;

/// One kept answer.
struct Kept {
    streams: Streams,
    stored: Instant,
}

/// The kept answers, keyed by (viewer, video id).
#[derive(Default)]
pub struct KeptAnswers {
    entries: Mutex<HashMap<(Uuid, String), Kept>>,
}

impl std::fmt::Debug for KeptAnswers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // A count only: the answers carry signed URLs.
        let count = self.entries.lock().map_or(0, |entries| entries.len());
        f.debug_struct("KeptAnswers")
            .field("answers", &count)
            .finish()
    }
}

impl KeptAnswers {
    /// Keeps `streams`, fetched as `user`, for their next request for
    /// `video_id`; a newer answer replaces an older one.
    pub fn keep(&self, user: Uuid, video_id: &str, streams: Streams, now: Instant, now_secs: u64) {
        // Poisoned: a panic mid-update; the next request fetches itself.
        let Ok(mut entries) = self.entries.lock() else {
            return;
        };
        entries.retain(|_, entry| usable(entry, now, now_secs));
        let key = (user, video_id.to_owned());
        if !entries.contains_key(&key)
            && entries.len() >= MAX_ENTRIES
            && let Some(oldest) = entries
                .iter()
                .min_by_key(|(_, entry)| entry.stored)
                .map(|(key, _)| key.clone())
        {
            entries.remove(&oldest);
        }
        entries.insert(
            key,
            Kept {
                streams,
                stored: now,
            },
        );
    }

    /// A copy of the answer kept for `user` and `video_id`; `None` when
    /// there is none, it is older than [`MAX_AGE`] or its links die
    /// within [`LINK_MARGIN_SECS`] of `now_secs` (epoch seconds).
    pub fn get(&self, user: Uuid, video_id: &str, now: Instant, now_secs: u64) -> Option<Streams> {
        let mut entries = self.entries.lock().ok()?;
        let key = (user, video_id.to_owned());
        let entry = entries.get(&key)?;
        if usable(entry, now, now_secs) {
            return Some(entry.streams.clone());
        }
        entries.remove(&key);
        None
    }

    /// Drops the answer kept for `user` and `video_id` (it did not play).
    pub fn drop_answer(&self, user: Uuid, video_id: &str) {
        if let Ok(mut entries) = self.entries.lock() {
            entries.remove(&(user, video_id.to_owned()));
        }
    }

    /// Drops every answer kept for `user` (their cookies changed or went).
    pub fn forget(&self, user: Uuid) {
        if let Ok(mut entries) = self.entries.lock() {
            entries.retain(|(owner, _), _| *owner != user);
        }
    }

    /// How many answers are kept (for the tests).
    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.lock().map_or(0, |entries| entries.len())
    }
}

/// Whether `entry` may still be served at `now` / `now_secs`.
fn usable(entry: &Kept, now: Instant, now_secs: u64) -> bool {
    now.saturating_duration_since(entry.stored) < MAX_AGE
        && links_expire_at(&entry.streams)
            .is_some_and(|expire| expire > now_secs.saturating_add(LINK_MARGIN_SECS))
}

/// When the first of the answer's links dies, in epoch seconds: the SABR
/// URL and every media URL that names an `expire`. `None` when none
/// does: such an answer is not kept for reuse (nothing says how long it
/// plays).
fn links_expire_at(streams: &Streams) -> Option<u64> {
    streams
        .video_streams
        .iter()
        .chain(&streams.audio_streams)
        .filter_map(|stream| stream.url.as_deref())
        .chain(streams.server_abr_streaming_url.as_deref())
        .filter_map(expire_param)
        .min()
}

/// The `expire` query value of one URL, if it has one.
fn expire_param(url: &str) -> Option<u64> {
    let (_, query) = url.split_once('?')?;
    query
        .split(['&', '#'])
        .find_map(|pair| pair.strip_prefix("expire="))
        .and_then(|value| value.parse().ok())
}

/// The current time in epoch seconds.
pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
#[path = "kept_answers_tests.rs"]
mod kept_answers_tests;
