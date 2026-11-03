//! [`Extractor`] implementation backed by the rustypipe crate.

use std::path::Path;

use model::search::{SearchFilter, SearchResult};
use model::streams::Streams;
use model::video_id::VideoId;
use rustypipe::client::RustyPipe;
use rustypipe::error::{Error, ExtractionError};
use rustypipe::model::YouTubeItem;
use rustypipe::param::search_filter::{ItemType, SearchFilter as RustySearchFilter};
use tokio::try_join;

use crate::convert;
use crate::extract_error::ExtractError;
use crate::extractor::Extractor;
use crate::search_convert;
use crate::search_convert::ItemTypeToken;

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
        let query = self.client.query();
        let (player, details) = try_join!(
            query.player(video_id.as_str()),
            query.video_details(video_id.as_str()),
        )
        .map_err(map_error)?;
        let mut streams = convert::streams_from_player(&player);
        convert::apply_details(&mut streams, &details);
        Ok(streams)
    }

    async fn search(
        &self,
        query: &str,
        filter: SearchFilter,
    ) -> Result<SearchResult, ExtractError> {
        if filter.is_music() {
            // rustypipe has no music search in 0.11.4 (see PLAN.md 3.5.1).
            return Ok(SearchResult::default());
        }
        let item_type = match filter {
            SearchFilter::Videos => Some(ItemType::Video),
            SearchFilter::Channels => Some(ItemType::Channel),
            SearchFilter::Playlists => Some(ItemType::Playlist),
            _ => None,
        };
        let mut rusty_filter = RustySearchFilter::new();
        if let Some(item_type) = item_type {
            rusty_filter = rusty_filter.item_type(item_type);
        }
        let client_query = self.client.query();
        let search = client_query
            .search_filter::<YouTubeItem, _>(query, &rusty_filter)
            .await
            .map_err(map_error)?;
        Ok(search_convert::search_result(
            &search.items,
            item_type,
            search.corrected_query.as_deref(),
            search.visitor_data.as_deref(),
        ))
    }

    async fn search_next(&self, nextpage: &str) -> Result<SearchResult, ExtractError> {
        let token = search_convert::decode_next(nextpage)?;
        let item_type = token.item_type.map(|item_type| item_type.to_item_type());
        let query = self.client.query();
        let paginator = query
            .continuation::<YouTubeItem, _>(
                token.ctoken,
                token.endpoint,
                token.visitor_data.as_deref(),
            )
            .await
            .map_err(map_error)?;
        Ok(search_convert::search_result(
            &paginator, item_type, None, None,
        ))
    }

    async fn suggestions(&self, query: &str) -> Result<Vec<String>, ExtractError> {
        let client_query = self.client.query();
        let suggestions = client_query
            .search_suggestion(query)
            .await
            .map_err(map_error)?;
        Ok(suggestions)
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
