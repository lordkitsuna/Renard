//! Stores the playability each upstream YouTube player answer showed
//! (lib-1), for the media-server feed's `membersOnly` / `ageRestricted`.

use db::{Db, ItemFlags};
use extractor::{Playability, PlayabilityRecorder};
use model::video_id::VideoId;

/// Writes [`Playability`] records to the `item_flags` table in the
/// background; a failed write is dropped (the flags are a hint).
#[derive(Clone)]
pub struct ItemFlagsRecorder {
    db: Db,
}

impl ItemFlagsRecorder {
    /// Records into `db`.
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// The flags one record stands for: a played video is neither
    /// members-only nor age-restricted; a refusal sets only its own flag.
    #[must_use]
    pub fn flags(playability: Playability) -> ItemFlags {
        match playability {
            Playability::Playable => ItemFlags {
                members_only: Some(false),
                age_restricted: Some(false),
            },
            Playability::AgeRestricted => ItemFlags {
                members_only: None,
                age_restricted: Some(true),
            },
            Playability::MembersOnly => ItemFlags {
                members_only: Some(true),
                age_restricted: None,
            },
        }
    }

    /// Writes one record, waiting for the database.
    pub async fn write(&self, video_id: &str, playability: Playability) {
        let _ = self
            .db
            .record_item_flags("youtube", video_id, Self::flags(playability))
            .await;
    }
}

impl PlayabilityRecorder for ItemFlagsRecorder {
    fn record(&self, video_id: &VideoId, playability: Playability) {
        let recorder = self.clone();
        let video_id = video_id.as_str().to_owned();
        tokio::spawn(async move { recorder.write(&video_id, playability).await });
    }
}
