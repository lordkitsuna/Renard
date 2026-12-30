//! The watch page's signed-in player answer, handed to the DASH manifest
//! route (decisions-f2). A signed-in watch used to ask YouTube for the
//! player twice within a second or two: once for the page and again when
//! its player loaded `/x/dash`. The page leaves its answer here and the
//! manifest route takes it, for the same viewer only and only for
//! [`HANDOFF_TTL`].
//!
//! The answer was fetched with the viewer's own session, so it is theirs
//! alone: an entry is keyed by (viewer, video) and never read for anyone
//! else; a guest has no viewer id and never asks.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use model::streams::Streams;
use uuid::Uuid;

/// How long a handed-over answer waits for its manifest request.
pub const HANDOFF_TTL: Duration = Duration::from_secs(60);
/// The most answers kept at once; the oldest goes first.
pub const MAX_ENTRIES: usize = 64;

/// One handed-over answer.
struct Handoff {
    streams: Streams,
    stored: Instant,
}

/// The pending answers, keyed by (viewer, video id).
#[derive(Default)]
pub struct PlayerHandoff {
    entries: Mutex<HashMap<(Uuid, String), Handoff>>,
}

impl std::fmt::Debug for PlayerHandoff {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // A count only: the answers carry signed URLs.
        let count = self.entries.lock().map_or(0, |entries| entries.len());
        f.debug_struct("PlayerHandoff")
            .field("answers", &count)
            .finish()
    }
}

impl PlayerHandoff {
    /// Keeps `streams`, fetched as `user`, for their manifest request for
    /// `video_id`; a newer answer replaces an older one.
    pub fn offer(&self, user: Uuid, video_id: &str, streams: Streams, now: Instant) {
        // Poisoned: a panic mid-update; the manifest then fetches itself.
        let Ok(mut entries) = self.entries.lock() else {
            return;
        };
        entries.retain(|_, entry| fresh(entry, now));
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
            Handoff {
                streams,
                stored: now,
            },
        );
    }

    /// The answer kept for `user` and `video_id`, removed from the map;
    /// `None` when there is none or it is older than [`HANDOFF_TTL`].
    pub fn take(&self, user: Uuid, video_id: &str, now: Instant) -> Option<Streams> {
        let mut entries = self.entries.lock().ok()?;
        let entry = entries.remove(&(user, video_id.to_owned()))?;
        fresh(&entry, now).then_some(entry.streams)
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

/// Whether `entry` is younger than [`HANDOFF_TTL`] at `now`.
fn fresh(entry: &Handoff, now: Instant) -> bool {
    now.saturating_duration_since(entry.stored) < HANDOFF_TTL
}

#[cfg(test)]
#[path = "player_handoff_tests.rs"]
mod player_handoff_tests;
