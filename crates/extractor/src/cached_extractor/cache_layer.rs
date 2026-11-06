use std::future::Future;
use std::sync::Arc;

use moka::future::Cache;

use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::playlist::Playlist;
use model::search::{SearchFilter, SearchResult};
use model::streams::Streams;
use model::video_id::VideoId;

use crate::cached_extractor::cache_config::CacheConfig;
use crate::cached_extractor::cache_keys::{ChannelNextKey, ChannelTabKey, SearchKey};
use crate::extract_error::ExtractError;
use crate::extractor::Extractor;

/// A caching decorator: each [`Extractor`] method is backed by its own
/// moka cache, so repeated calls for the same arguments hit the cache;
/// when the upstream throttles or errors, the last good value is served
/// instead, while it stays within its stale TTL.
pub struct CachedExtractor<E> {
    inner: Arc<E>,
    streams: Cache<VideoId, Streams>,
    streams_stale: Cache<VideoId, Streams>,
    search: Cache<SearchKey, SearchResult>,
    search_stale: Cache<SearchKey, SearchResult>,
    search_next: Cache<String, SearchResult>,
    search_next_stale: Cache<String, SearchResult>,
    suggestions: Cache<String, Vec<String>>,
    suggestions_stale: Cache<String, Vec<String>>,
    channel: Cache<String, Channel>,
    channel_stale: Cache<String, Channel>,
    channel_by_name: Cache<String, Channel>,
    channel_by_name_stale: Cache<String, Channel>,
    channel_next: Cache<ChannelNextKey, StreamsPage>,
    channel_next_stale: Cache<ChannelNextKey, StreamsPage>,
    channel_tab: Cache<ChannelTabKey, ChannelTabPage>,
    channel_tab_stale: Cache<ChannelTabKey, ChannelTabPage>,
    playlist: Cache<String, Playlist>,
    playlist_stale: Cache<String, Playlist>,
    playlist_next: Cache<ChannelNextKey, StreamsPage>,
    playlist_next_stale: Cache<ChannelNextKey, StreamsPage>,
}

impl<E> CachedExtractor<E> {
    /// Wraps `inner` in per-method caches configured by `config`.
    pub fn new(inner: E, config: CacheConfig) -> Self {
        Self {
            inner: Arc::new(inner),
            streams: super::cache_build::build_cache(config.streams_ttl, config.streams_max),
            streams_stale: super::cache_build::build_cache(
                config.streams_stale_ttl,
                config.streams_max,
            ),
            search: super::cache_build::build_cache(config.search_ttl, config.search_max),
            search_stale: super::cache_build::build_cache(
                config.search_stale_ttl,
                config.search_max,
            ),
            search_next: super::cache_build::build_cache(
                config.search_next_ttl,
                config.search_next_max,
            ),
            search_next_stale: super::cache_build::build_cache(
                config.search_next_stale_ttl,
                config.search_next_max,
            ),
            suggestions: super::cache_build::build_cache(
                config.suggestions_ttl,
                config.suggestions_max,
            ),
            suggestions_stale: super::cache_build::build_cache(
                config.suggestions_stale_ttl,
                config.suggestions_max,
            ),
            channel: super::cache_build::build_cache(config.channel_ttl, config.channel_max),
            channel_stale: super::cache_build::build_cache(
                config.channel_stale_ttl,
                config.channel_max,
            ),
            channel_by_name: super::cache_build::build_cache(
                config.channel_by_name_ttl,
                config.channel_by_name_max,
            ),
            channel_by_name_stale: super::cache_build::build_cache(
                config.channel_by_name_stale_ttl,
                config.channel_by_name_max,
            ),
            channel_next: super::cache_build::build_cache(
                config.channel_next_ttl,
                config.channel_next_max,
            ),
            channel_next_stale: super::cache_build::build_cache(
                config.channel_next_stale_ttl,
                config.channel_next_max,
            ),
            channel_tab: super::cache_build::build_cache(
                config.channel_tab_ttl,
                config.channel_tab_max,
            ),
            channel_tab_stale: super::cache_build::build_cache(
                config.channel_tab_stale_ttl,
                config.channel_tab_max,
            ),
            playlist: super::cache_build::build_cache(config.playlist_ttl, config.playlist_max),
            playlist_stale: super::cache_build::build_cache(
                config.playlist_stale_ttl,
                config.playlist_max,
            ),
            playlist_next: super::cache_build::build_cache(
                config.playlist_next_ttl,
                config.playlist_next_max,
            ),
            playlist_next_stale: super::cache_build::build_cache(
                config.playlist_next_stale_ttl,
                config.playlist_next_max,
            ),
        }
    }
}

impl<E: Extractor + Send + Sync + 'static> Extractor for CachedExtractor<E> {
    /// Fetches `GET /streams/{videoId}`, cached per video id.
    fn streams(
        &self,
        video_id: &VideoId,
    ) -> impl Future<Output = Result<Streams, ExtractError>> + Send {
        let fresh = &self.streams;
        let stale = &self.streams_stale;
        let inner = &self.inner;
        async move {
            let key = video_id.clone();
            let key2 = key.clone();
            let fetch = async move { inner.streams(&key2).await };
            super::stale::fetch_or_stale(fresh, stale, key, fetch).await
        }
    }

    /// Searches YouTube, cached per query and filter.
    fn search(
        &self,
        query: &str,
        filter: SearchFilter,
    ) -> impl Future<Output = Result<SearchResult, ExtractError>> + Send {
        let fresh = &self.search;
        let stale = &self.search_stale;
        let inner = &self.inner;
        async move {
            let key = SearchKey {
                query: query.to_owned(),
                filter: filter.as_str(),
            };
            let fetch = async move { inner.search(query, filter).await };
            super::stale::fetch_or_stale(fresh, stale, key, fetch).await
        }
    }

    /// Fetches the next search page, cached per token.
    fn search_next(
        &self,
        nextpage: &str,
    ) -> impl Future<Output = Result<SearchResult, ExtractError>> + Send {
        let fresh = &self.search_next;
        let stale = &self.search_next_stale;
        let inner = &self.inner;
        async move {
            let key = nextpage.to_owned();
            let key2 = key.clone();
            let fetch = async move { inner.search_next(&key2).await };
            super::stale::fetch_or_stale(fresh, stale, key, fetch).await
        }
    }

    /// Returns YouTube search suggestions, cached per query.
    fn suggestions(
        &self,
        query: &str,
    ) -> impl Future<Output = Result<Vec<String>, ExtractError>> + Send {
        let fresh = &self.suggestions;
        let stale = &self.suggestions_stale;
        let inner = &self.inner;
        async move {
            let key = query.to_owned();
            let key2 = key.clone();
            let fetch = async move { inner.suggestions(&key2).await };
            super::stale::fetch_or_stale(fresh, stale, key, fetch).await
        }
    }

    /// Fetches a channel, cached per id.
    fn channel(&self, id: &str) -> impl Future<Output = Result<Channel, ExtractError>> + Send {
        let fresh = &self.channel;
        let stale = &self.channel_stale;
        let inner = &self.inner;
        async move {
            let key = id.to_owned();
            let key2 = key.clone();
            let fetch = async move { inner.channel(&key2).await };
            super::stale::fetch_or_stale(fresh, stale, key, fetch).await
        }
    }

    /// Fetches a channel by name or handle, cached per name.
    fn channel_by_name(
        &self,
        name: &str,
    ) -> impl Future<Output = Result<Channel, ExtractError>> + Send {
        let fresh = &self.channel_by_name;
        let stale = &self.channel_by_name_stale;
        let inner = &self.inner;
        async move {
            let key = name.to_owned();
            let key2 = key.clone();
            let fetch = async move { inner.channel_by_name(&key2).await };
            super::stale::fetch_or_stale(fresh, stale, key, fetch).await
        }
    }

    /// Fetches the channel's next Videos page, cached per id and token.
    fn channel_next(
        &self,
        id: &str,
        nextpage: &str,
    ) -> impl Future<Output = Result<StreamsPage, ExtractError>> + Send {
        let fresh = &self.channel_next;
        let stale = &self.channel_next_stale;
        let inner = &self.inner;
        async move {
            let key = ChannelNextKey {
                id: id.to_owned(),
                nextpage: nextpage.to_owned(),
            };
            let fetch = async move { inner.channel_next(id, nextpage).await };
            super::stale::fetch_or_stale(fresh, stale, key, fetch).await
        }
    }

    /// Fetches a channel tab page, cached per data and nextpage.
    fn channel_tab(
        &self,
        data: &str,
        nextpage: Option<&str>,
    ) -> impl Future<Output = Result<ChannelTabPage, ExtractError>> + Send {
        let fresh = &self.channel_tab;
        let stale = &self.channel_tab_stale;
        let inner = &self.inner;
        async move {
            let key = ChannelTabKey {
                data: data.to_owned(),
                nextpage: nextpage.map(str::to_owned),
            };
            let fetch = async move { inner.channel_tab(data, nextpage).await };
            super::stale::fetch_or_stale(fresh, stale, key, fetch).await
        }
    }

    /// Fetches a playlist, cached per id.
    fn playlist(&self, id: &str) -> impl Future<Output = Result<Playlist, ExtractError>> + Send {
        let fresh = &self.playlist;
        let stale = &self.playlist_stale;
        let inner = &self.inner;
        async move {
            let key = id.to_owned();
            let key2 = key.clone();
            let fetch = async move { inner.playlist(&key2).await };
            super::stale::fetch_or_stale(fresh, stale, key, fetch).await
        }
    }

    /// Fetches the playlist's next page, cached per id and token.
    fn playlist_next(
        &self,
        id: &str,
        nextpage: &str,
    ) -> impl Future<Output = Result<StreamsPage, ExtractError>> + Send {
        let fresh = &self.playlist_next;
        let stale = &self.playlist_next_stale;
        let inner = &self.inner;
        async move {
            let key = ChannelNextKey {
                id: id.to_owned(),
                nextpage: nextpage.to_owned(),
            };
            let fetch = async move { inner.playlist_next(id, nextpage).await };
            super::stale::fetch_or_stale(fresh, stale, key, fetch).await
        }
    }
}
