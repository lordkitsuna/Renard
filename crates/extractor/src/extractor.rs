//! The trait every video source implements.

use std::future::Future;

use model::search::{SearchFilter, SearchResult};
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

    /// Searches YouTube with `query`, restricted to the item types in `filter`.
    fn search(
        &self,
        query: &str,
        filter: SearchFilter,
    ) -> impl Future<Output = Result<SearchResult, ExtractError>> + Send;

    /// Fetches the next search page encoded in `nextpage`.
    fn search_next(
        &self,
        nextpage: &str,
    ) -> impl Future<Output = Result<SearchResult, ExtractError>> + Send;

    /// Returns YouTube search suggestions for the partial `query`.
    fn suggestions(
        &self,
        query: &str,
    ) -> impl Future<Output = Result<Vec<String>, ExtractError>> + Send;
}
