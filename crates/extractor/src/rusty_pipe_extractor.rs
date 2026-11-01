//! [`Extractor`] implementation backed by the rustypipe crate.

use std::path::Path;

use model::streams::Streams;
use model::video_id::VideoId;
use rustypipe::client::RustyPipe;
use rustypipe::error::{Error, ExtractionError};

use crate::convert;
use crate::extract_error::ExtractError;
use crate::extractor::Extractor;

/// An [`Extractor`] that queries YouTube through rustypipe.
pub struct RustyPipeExtractor {
    client: RustyPipe,
}

impl RustyPipeExtractor {
    /// Creates an extractor with a rustypipe client that caches its data in
    /// `storage_dir`.
    pub fn new(storage_dir: &Path) -> Result<Self, ExtractError> {
        let client = RustyPipe::builder().storage_dir(storage_dir).build()?;
        Ok(Self { client })
    }
}

impl Extractor for RustyPipeExtractor {
    async fn streams(&self, video_id: &VideoId) -> Result<Streams, ExtractError> {
        let player = self
            .client
            .query()
            .player(video_id.as_str())
            .await
            .map_err(map_error)?;
        Ok(convert::streams_from_player(&player))
    }
}

/// Maps a rustypipe [`Error`] onto an [`ExtractError`].
fn map_error(error: Error) -> ExtractError {
    match error {
        Error::Extraction(extraction) => match extraction {
            ExtractionError::NotFound { .. } => ExtractError::NotFound,
            ExtractionError::Unavailable { msg, .. } => ExtractError::Unavailable { reason: msg },
            other => ExtractError::Upstream(Error::Extraction(other)),
        },
        other => ExtractError::Upstream(other),
    }
}
