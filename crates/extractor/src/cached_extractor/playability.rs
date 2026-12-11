//! What each upstream streams answer taught about a video's playability,
//! handed to an optional [`PlayabilityRecorder`] (lib-1): the media-server
//! feed reports `membersOnly` / `ageRestricted` from these records.

use model::streams::Streams;
use model::video_id::VideoId;

use crate::extract_error::{ExtractError, UnavailableKind};

/// What one anonymous streams answer says about a video.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Playability {
    /// The video played: neither age-restricted nor members-only.
    Playable,
    /// YouTube refused it as age-restricted.
    AgeRestricted,
    /// YouTube refused it as members-only.
    MembersOnly,
}

impl Playability {
    /// The lasting fact in a streams answer, if any. Bot walls, throttling,
    /// network failures and other refusals teach nothing about the video.
    pub fn of(result: &Result<Streams, ExtractError>) -> Option<Self> {
        match result {
            Ok(_) => Some(Self::Playable),
            Err(error) => match error.unavailable_kind() {
                Some(UnavailableKind::AgeRestricted) => Some(Self::AgeRestricted),
                Some(UnavailableKind::MembersOnly) => Some(Self::MembersOnly),
                _ => None,
            },
        }
    }
}

/// Receives the playability learned from each upstream streams answer.
///
/// Called on the request path, so implementations must return at once
/// (spawn any storage work) and swallow every failure.
pub trait PlayabilityRecorder: Send + Sync {
    /// Records what an upstream answer for `video_id` showed.
    fn record(&self, video_id: &VideoId, playability: Playability);
}
