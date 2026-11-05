use std::cmp::Eq;
use std::future::Future;
use std::hash::Hash;
use std::sync::Arc;
use std::time::Duration;

use moka::future::Cache;

use model::channel::{Channel, ChannelPage, ChannelTabPage};
use model::search::{SearchFilter, SearchResult};
use model::streams::Streams;
use model::video_id::VideoId;

use crate::cached_extractor::cache_config::CacheConfig;
use crate::cached_extractor::cache_keys::{ChannelNextKey, ChannelTabKey, SearchKey};
use crate::extract_error::ExtractError;
use crate::extractor::Extractor;

/// A caching decorator: each [`Extractor`] method is backed by its own
/// moka cache, so repeated calls for the same arguments hit the cache.
pub struct CachedExtractor<E> {
    inner: Arc<E>,
    streams: Cache<VideoId, Streams>,
    search: Cache<SearchKey, SearchResult>,
    search_next: Cache<String, SearchResult>,
    suggestions: Cache<String, Vec<String>>,
    channel: Cache<String, Channel>,
    channel_by_name: Cache<String, Channel>,
    channel_next: Cache<ChannelNextKey, ChannelPage>,
    channel_tab: Cache<ChannelTabKey, ChannelTabPage>,
}

impl<E> CachedExtractor<E> {
    /// Wraps `inner` in per-method caches configured by `config`.
    pub fn new(inner: E, config: CacheConfig) -> Self {
        Self {
            inner: Arc::new(inner),
            streams: build_cache(config.streams_ttl, config.streams_max),
            search: build_cache(config.search_ttl, config.search_max),
            search_next: build_cache(config.search_next_ttl, config.search_next_max),
            suggestions: build_cache(config.suggestions_ttl, config.suggestions_max),
            channel: build_cache(config.channel_ttl, config.channel_max),
            channel_by_name: build_cache(config.channel_by_name_ttl, config.channel_by_name_max),
            channel_next: build_cache(config.channel_next_ttl, config.channel_next_max),
            channel_tab: build_cache(config.channel_tab_ttl, config.channel_tab_max),
        }
    }
}

fn build_cache<K, V>(ttl: Duration, max: u64) -> Cache<K, V>
where
    K: Hash + Eq + Send + Sync + 'static,
    V: Clone + Send + Sync + 'static,
{
    Cache::builder().max_capacity(max).time_to_live(ttl).build()
}

impl<E: Extractor + Send + Sync + 'static> Extractor for CachedExtractor<E> {
    /// Fetches `GET /streams/{videoId}`, cached per video id.
    fn streams(
        &self,
        video_id: &VideoId,
    ) -> impl Future<Output = Result<Streams, ExtractError>> + Send {
        let cache = &self.streams;
        let inner = &self.inner;
        async move {
            let key = video_id.clone();
            let key2 = key.clone();
            match cache
                .try_get_with(key, async move { inner.streams(&key2).await })
                .await
            {
                Ok(streams) => Ok(streams),
                Err(error) => Err((*error).clone()),
            }
        }
    }

    /// Searches YouTube, cached per query and filter.
    fn search(
        &self,
        query: &str,
        filter: SearchFilter,
    ) -> impl Future<Output = Result<SearchResult, ExtractError>> + Send {
        let cache = &self.search;
        let inner = &self.inner;
        async move {
            let key = SearchKey {
                query: query.to_owned(),
                filter: filter.as_str(),
            };
            match cache
                .try_get_with(key, async move { inner.search(query, filter).await })
                .await
            {
                Ok(result) => Ok(result),
                Err(error) => Err((*error).clone()),
            }
        }
    }

    /// Fetches the next search page, cached per token.
    fn search_next(
        &self,
        nextpage: &str,
    ) -> impl Future<Output = Result<SearchResult, ExtractError>> + Send {
        let cache = &self.search_next;
        let inner = &self.inner;
        async move {
            let key = nextpage.to_owned();
            let key2 = key.clone();
            match cache
                .try_get_with(key, async move { inner.search_next(&key2).await })
                .await
            {
                Ok(result) => Ok(result),
                Err(error) => Err((*error).clone()),
            }
        }
    }

    /// Returns YouTube search suggestions, cached per query.
    fn suggestions(
        &self,
        query: &str,
    ) -> impl Future<Output = Result<Vec<String>, ExtractError>> + Send {
        let cache = &self.suggestions;
        let inner = &self.inner;
        async move {
            let key = query.to_owned();
            let key2 = key.clone();
            match cache
                .try_get_with(key, async move { inner.suggestions(&key2).await })
                .await
            {
                Ok(suggestions) => Ok(suggestions),
                Err(error) => Err((*error).clone()),
            }
        }
    }

    /// Fetches a channel, cached per id.
    fn channel(&self, id: &str) -> impl Future<Output = Result<Channel, ExtractError>> + Send {
        let cache = &self.channel;
        let inner = &self.inner;
        async move {
            let key = id.to_owned();
            let key2 = key.clone();
            match cache
                .try_get_with(key, async move { inner.channel(&key2).await })
                .await
            {
                Ok(channel) => Ok(channel),
                Err(error) => Err((*error).clone()),
            }
        }
    }

    /// Fetches a channel by name or handle, cached per name.
    fn channel_by_name(
        &self,
        name: &str,
    ) -> impl Future<Output = Result<Channel, ExtractError>> + Send {
        let cache = &self.channel_by_name;
        let inner = &self.inner;
        async move {
            let key = name.to_owned();
            let key2 = key.clone();
            match cache
                .try_get_with(key, async move { inner.channel_by_name(&key2).await })
                .await
            {
                Ok(channel) => Ok(channel),
                Err(error) => Err((*error).clone()),
            }
        }
    }

    /// Fetches the channel's next Videos page, cached per id and token.
    fn channel_next(
        &self,
        id: &str,
        nextpage: &str,
    ) -> impl Future<Output = Result<ChannelPage, ExtractError>> + Send {
        let cache = &self.channel_next;
        let inner = &self.inner;
        async move {
            let key = ChannelNextKey {
                id: id.to_owned(),
                nextpage: nextpage.to_owned(),
            };
            match cache
                .try_get_with(key, async move { inner.channel_next(id, nextpage).await })
                .await
            {
                Ok(page) => Ok(page),
                Err(error) => Err((*error).clone()),
            }
        }
    }

    /// Fetches a channel tab page, cached per data and nextpage.
    fn channel_tab(
        &self,
        data: &str,
        nextpage: Option<&str>,
    ) -> impl Future<Output = Result<ChannelTabPage, ExtractError>> + Send {
        let cache = &self.channel_tab;
        let inner = &self.inner;
        async move {
            let key = ChannelTabKey {
                data: data.to_owned(),
                nextpage: nextpage.map(str::to_owned),
            };
            match cache
                .try_get_with(key, async move { inner.channel_tab(data, nextpage).await })
                .await
            {
                Ok(page) => Ok(page),
                Err(error) => Err((*error).clone()),
            }
        }
    }
}
