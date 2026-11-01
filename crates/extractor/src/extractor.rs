//! The trait every video source implements.

use std::future::Future;

use model::streams::Streams;
use model::video_id::VideoId;

use crate::extract_error::ExtractError;

/// A source of stream metadata for YouTube videos.
pub trait Extractor {
    /// Fetches the `GET /streams/{videoId}` payload for `video_id`.
    fn streams(
        &self,
        video_id: &VideoId,
    ) -> impl Future<Output = Result<Streams, ExtractError>> + Send;
}
