//! [`Extractor`] implementation backed by the rustypipe crate.

use std::path::Path;
use std::sync::Arc;

use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::music_search::MusicSearchKind;
use model::playlist::Playlist;
use model::search::{SearchFilter, SearchResult};
use model::streams::Streams;
use model::video_id::VideoId;
use rustypipe::client::RustyPipe;
use rustypipe::error::{Error, ExtractionError};
use rustypipe::model::{PlaylistItem, UrlTarget, VideoItem, YouTubeItem};
use rustypipe::param::ChannelVideoTab;
use rustypipe::param::search_filter::{Feature, ItemType, SearchFilter as RustySearchFilter};
use tokio::try_join;

use crate::channel_convert;
use crate::comments_convert;
use crate::convert;
use crate::extract_error::{ExtractError, map_error};
use crate::extractor::Extractor;
use crate::playlist_convert;
use crate::search_convert;

/// An [`Extractor`] that queries YouTube through rustypipe.
pub struct RustyPipeExtractor {
    client: RustyPipe,
}

impl RustyPipeExtractor {
    /// Creates an extractor with a rustypipe client that caches its data in
    /// `storage_dir`.
    pub fn new(storage_dir: &Path) -> Result<Self, ExtractError> {
        let client = RustyPipe::builder()
            .storage_dir(storage_dir)
            .build()
            .map_err(|source| ExtractError::Upstream(Arc::new(source)))?;
        Ok(Self { client })
    }
}

impl Extractor for RustyPipeExtractor {
    async fn streams(&self, video_id: &VideoId) -> Result<Streams, ExtractError> {
        let query = self.client.query();
        let (player, details) = Box::pin(async {
            try_join!(
                query.player(video_id.as_str()),
                query.video_details(video_id.as_str()),
            )
        })
        .await
        .map_err(map_error)?;
        let mut streams = convert::streams_from_player(&player);
        convert::apply_details(&mut streams, &details);
        Ok(streams)
    }

    async fn comments(&self, video_id: &VideoId) -> Result<CommentsPage, ExtractError> {
        let query = self.client.query();
        let details = Box::pin(query.video_details(video_id.as_str()))
            .await
            .map_err(map_error)?;
        let Some(ctoken) = details.top_comments.ctoken.clone() else {
            return Ok(CommentsPage {
                comments: Vec::new(),
                nextpage: None,
                disabled: true,
                comment_count: 0,
            });
        };
        let paginator = Box::pin(query.video_comments(&ctoken, details.visitor_data.as_deref()))
            .await
            .map_err(map_error)?;
        let comment_count = paginator.count.map(|count| count as i64).unwrap_or(-1);
        Ok(comments_convert::comments_from(&paginator, comment_count))
    }

    async fn comments_next(
        &self,
        _video_id: &VideoId,
        nextpage: &str,
    ) -> Result<CommentsPage, ExtractError> {
        let token = search_convert::decode_next(nextpage)?;
        let query = self.client.query();
        let paginator = Box::pin(query.video_comments(&token.ctoken, None))
            .await
            .map_err(map_error)?;
        Ok(comments_convert::comments_from(&paginator, -1))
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
            // Shorts, films, shows and podcasts have no YouTube search
            // filter of their own: the closest supported behaviour is the
            // plain video filter (docs/inventory/api-routes.md).
            SearchFilter::Videos
            | SearchFilter::Shorts
            | SearchFilter::Films
            | SearchFilter::Shows
            | SearchFilter::Podcasts => Some(ItemType::Video),
            SearchFilter::Streams => Some(ItemType::Video),
            SearchFilter::Channels => Some(ItemType::Channel),
            SearchFilter::Playlists => Some(ItemType::Playlist),
            _ => None,
        };
        let mut rusty_filter = RustySearchFilter::new();
        if let Some(item_type) = item_type {
            rusty_filter = rusty_filter.item_type(item_type);
        }
        if matches!(filter, SearchFilter::Streams) {
            rusty_filter = rusty_filter.feature(Feature::IsLive);
        }
        let client_query = self.client.query();
        let search = Box::pin(client_query.search_filter::<YouTubeItem, _>(query, &rusty_filter))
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
        let paginator = Box::pin(query.continuation::<YouTubeItem, _>(
            token.ctoken,
            token.endpoint,
            token.visitor_data.as_deref(),
        ))
        .await
        .map_err(map_error)?;
        Ok(search_convert::search_result(
            &paginator, item_type, None, None,
        ))
    }

    async fn music_search(
        &self,
        query: &str,
        kind: MusicSearchKind,
    ) -> Result<SearchResult, ExtractError> {
        Box::pin(crate::music_search_fetch::search(&self.client, query, kind)).await
    }

    async fn music_search_next(&self, nextpage: &str) -> Result<SearchResult, ExtractError> {
        Box::pin(crate::music_search_fetch::next(&self.client, nextpage)).await
    }

    async fn suggestions(&self, query: &str) -> Result<Vec<String>, ExtractError> {
        let client_query = self.client.query();
        let suggestions = Box::pin(client_query.search_suggestion(query))
            .await
            .map_err(map_error)?;
        Ok(suggestions)
    }

    async fn channel(&self, id: &str) -> Result<Channel, ExtractError> {
        let query = self.client.query();
        let rusty_channel = Box::pin(query.channel_videos(id))
            .await
            .map_err(map_error)?;
        Ok(channel_convert::channel(&rusty_channel))
    }

    async fn channel_by_name(&self, name: &str) -> Result<Channel, ExtractError> {
        let url = if let Some(handle) = name.strip_prefix('@') {
            format!("https://www.youtube.com/@{handle}")
        } else {
            format!("https://www.youtube.com/user/{name}")
        };
        let query = self.client.query();
        let target = Box::pin(query.resolve_url(&url, false))
            .await
            .map_err(|_| ExtractError::NotFound)?;
        let UrlTarget::Channel { id } = target else {
            return Err(ExtractError::NotFound);
        };
        self.channel(&id).await
    }

    async fn channel_next(&self, _id: &str, nextpage: &str) -> Result<StreamsPage, ExtractError> {
        let token = search_convert::decode_next(nextpage)?;
        let query = self.client.query();
        let paginator = Box::pin(query.continuation::<VideoItem, _>(
            token.ctoken,
            token.endpoint,
            token.visitor_data.as_deref(),
        ))
        .await
        .map_err(map_error)?;
        Ok(channel_convert::channel_page(&paginator, None))
    }

    async fn channel_tab(
        &self,
        data: &str,
        nextpage: Option<&str>,
    ) -> Result<ChannelTabPage, ExtractError> {
        let tab_data = channel_convert::decode_tab_data(data)?;
        let query = self.client.query();
        if let Some(nextpage) = nextpage {
            let token = search_convert::decode_next(nextpage)?;
            return match tab_data.tab.as_str() {
                "shorts" | "livestreams" => {
                    let paginator = Box::pin(query.continuation::<VideoItem, _>(
                        token.ctoken,
                        token.endpoint,
                        token.visitor_data.as_deref(),
                    ))
                    .await
                    .map_err(map_error)?;
                    Ok(channel_convert::channel_tab_page(&paginator, None))
                }
                "playlists" => {
                    let paginator = Box::pin(query.continuation::<PlaylistItem, _>(
                        token.ctoken,
                        token.endpoint,
                        token.visitor_data.as_deref(),
                    ))
                    .await
                    .map_err(map_error)?;
                    Ok(channel_convert::playlist_tab_page(&paginator, None))
                }
                _ => Err(ExtractError::BadTabData),
            };
        }
        match tab_data.tab.as_str() {
            "shorts" => {
                let rusty_channel = Box::pin(
                    query.channel_videos_tab(&tab_data.channel_id, ChannelVideoTab::Shorts),
                )
                .await
                .map_err(map_error)?;
                Ok(channel_convert::channel_tab_page(
                    &rusty_channel.content,
                    rusty_channel.visitor_data.as_deref(),
                ))
            }
            "livestreams" => {
                let rusty_channel =
                    Box::pin(query.channel_videos_tab(&tab_data.channel_id, ChannelVideoTab::Live))
                        .await
                        .map_err(map_error)?;
                Ok(channel_convert::channel_tab_page(
                    &rusty_channel.content,
                    rusty_channel.visitor_data.as_deref(),
                ))
            }
            "playlists" => {
                let rusty_channel = Box::pin(query.channel_playlists(&tab_data.channel_id))
                    .await
                    .map_err(map_error)?;
                Ok(channel_convert::playlist_tab_page(
                    &rusty_channel.content,
                    rusty_channel.visitor_data.as_deref(),
                ))
            }
            _ => Err(ExtractError::BadTabData),
        }
    }

    async fn playlist(&self, id: &str) -> Result<Playlist, ExtractError> {
        let query = self.client.query();
        let rusty_playlist = Box::pin(query.playlist(id)).await.map_err(|e| match e {
            // Browsing a deleted or nonexistent playlist gets an HTTP 400 from
            // YouTube rather than a 404; clients expect "not found" here.
            Error::Extraction(ExtractionError::BadRequest(_)) => ExtractError::NotFound,
            other => map_error(other),
        })?;
        Ok(playlist_convert::playlist(&rusty_playlist))
    }

    async fn playlist_next(&self, _id: &str, nextpage: &str) -> Result<StreamsPage, ExtractError> {
        let token = search_convert::decode_next(nextpage)?;
        let query = self.client.query();
        let paginator = Box::pin(query.continuation::<VideoItem, _>(
            token.ctoken,
            token.endpoint,
            token.visitor_data.as_deref(),
        ))
        .await
        .map_err(map_error)?;
        Ok(playlist_convert::playlist_page(&paginator, None))
    }
}

/// The Innertube client identity whose player response feeds a SABR
/// session.
///
/// [`RustyPipeExtractor`]'s stream extraction (via `query.player()`) uses
/// rustypipe's `player_client_order`. With no botguard configured (this
/// project never configures one) that order starts with `Ios`, so the
/// `serverAbrStreamingUrl` and `videoPlaybackUstreamerConfig` we serve
/// SABR from are the IOS client's. A SABR session must present exactly
/// this identity; callers take it from here — the same constants the
/// extractor's player request uses — never from a private copy.
pub fn sabr_client_identity() -> rustypipe::client::InnertubeClientIdentity {
    rustypipe::client::innertube_client_identity(rustypipe::client::ClientType::Ios)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The identity a SABR session must present is the identity of the
    /// client that actually produced the player response: the first
    /// client in rustypipe's player order, with the same values.
    #[test]
    fn sabr_identity_matches_the_extractor_player_client() {
        let client = RustyPipe::builder().build().expect("client builds offline");
        let order = client.query().player_client_order();
        let producing = order[0];
        assert_eq!(
            producing,
            rustypipe::client::ClientType::Ios,
            "player_client_order changed: the SABR identity must follow the first client"
        );
        assert_eq!(
            sabr_client_identity(),
            rustypipe::client::innertube_client_identity(producing),
            "SABR identity drifted from the extractor's client values"
        );
        let identity = sabr_client_identity();
        assert_eq!(
            identity.client_name, 5,
            "IOS is clientName 5 in the Innertube enum"
        );
        assert!(!identity.client_version.is_empty());
        assert!(identity.user_agent.starts_with("com.google.ios.youtube/"));
    }
}
