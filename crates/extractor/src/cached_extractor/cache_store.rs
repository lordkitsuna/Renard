use std::sync::Arc;

use moka::future::Cache;

use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::playlist::Playlist;
use model::search::SearchResult;
use model::streams::Streams;
use model::video_id::VideoId;

use crate::cached_extractor::cache_config::CacheConfig;
use crate::cached_extractor::cache_keys::{ChannelNextKey, ChannelTabKey, SearchKey};
use crate::cached_extractor::persistent::PersistentCache;
use crate::cached_extractor::playability::PlayabilityRecorder;

/// A caching decorator: each [`Extractor`] method is backed by its own
/// moka cache, so repeated calls for the same arguments hit the cache;
/// when the upstream throttles or errors, the last good value is served
/// instead, while it stays within its stale TTL.
pub struct CachedExtractor<E> {
    pub(crate) inner: Arc<E>,
    pub(crate) streams: Cache<VideoId, Arc<Streams>>,
    pub(crate) streams_stale: Cache<VideoId, Arc<Streams>>,
    pub(crate) comments: Cache<VideoId, Arc<CommentsPage>>,
    pub(crate) comments_stale: Cache<VideoId, Arc<CommentsPage>>,
    pub(in crate::cached_extractor) comments_next: Cache<ChannelNextKey, Arc<CommentsPage>>,
    pub(in crate::cached_extractor) comments_next_stale: Cache<ChannelNextKey, Arc<CommentsPage>>,
    pub(in crate::cached_extractor) search: Cache<SearchKey, Arc<SearchResult>>,
    pub(in crate::cached_extractor) search_stale: Cache<SearchKey, Arc<SearchResult>>,
    pub(in crate::cached_extractor) music_search: Cache<String, Arc<SearchResult>>,
    pub(in crate::cached_extractor) music_search_stale: Cache<String, Arc<SearchResult>>,
    pub(crate) search_next: Cache<String, Arc<SearchResult>>,
    pub(crate) search_next_stale: Cache<String, Arc<SearchResult>>,
    pub(crate) music_search_next: Cache<String, Arc<SearchResult>>,
    pub(crate) music_search_next_stale: Cache<String, Arc<SearchResult>>,
    pub(crate) suggestions: Cache<String, Arc<Vec<String>>>,
    pub(crate) suggestions_stale: Cache<String, Arc<Vec<String>>>,
    pub(crate) channel: Cache<String, Arc<Channel>>,
    pub(crate) channel_stale: Cache<String, Arc<Channel>>,
    pub(crate) channel_by_name: Cache<String, Arc<Channel>>,
    pub(crate) channel_by_name_stale: Cache<String, Arc<Channel>>,
    pub(in crate::cached_extractor) channel_next: Cache<ChannelNextKey, Arc<StreamsPage>>,
    pub(in crate::cached_extractor) channel_next_stale: Cache<ChannelNextKey, Arc<StreamsPage>>,
    pub(in crate::cached_extractor) channel_tab: Cache<ChannelTabKey, Arc<ChannelTabPage>>,
    pub(in crate::cached_extractor) channel_tab_stale: Cache<ChannelTabKey, Arc<ChannelTabPage>>,
    pub(crate) playlist: Cache<String, Arc<Playlist>>,
    pub(crate) playlist_stale: Cache<String, Arc<Playlist>>,
    pub(in crate::cached_extractor) playlist_next: Cache<ChannelNextKey, Arc<StreamsPage>>,
    pub(in crate::cached_extractor) playlist_next_stale: Cache<ChannelNextKey, Arc<StreamsPage>>,
    pub(crate) config: CacheConfig,
    pub(crate) persistent: Option<Arc<dyn PersistentCache>>,
    pub(crate) playability: Option<Arc<dyn PlayabilityRecorder>>,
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
            comments: super::cache_build::build_cache(config.comments_ttl, config.comments_max),
            comments_stale: super::cache_build::build_cache(
                config.comments_stale_ttl,
                config.comments_max,
            ),
            comments_next: super::cache_build::build_cache(
                config.comments_next_ttl,
                config.comments_next_max,
            ),
            comments_next_stale: super::cache_build::build_cache(
                config.comments_next_stale_ttl,
                config.comments_next_max,
            ),
            search: super::cache_build::build_cache(config.search_ttl, config.search_max),
            search_stale: super::cache_build::build_cache(
                config.search_stale_ttl,
                config.search_max,
            ),
            music_search: super::cache_build::build_cache(config.search_ttl, config.search_max),
            music_search_stale: super::cache_build::build_cache(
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
            music_search_next: super::cache_build::build_cache(
                config.search_next_ttl,
                config.search_next_max,
            ),
            music_search_next_stale: super::cache_build::build_cache(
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
            config,
            persistent: None,
            playability: None,
        }
    }

    /// Also consults the persistent (second-level) cache behind the
    /// in-memory ones for streams, channels and playlists.
    #[must_use]
    pub fn with_persistent(mut self, persistent: Arc<dyn PersistentCache>) -> Self {
        self.persistent = Some(persistent);
        self
    }

    /// Reports what each upstream streams answer showed about the video's
    /// playability (answers served from a cache are not reported again).
    #[must_use]
    pub fn with_playability_recorder(mut self, recorder: Arc<dyn PlayabilityRecorder>) -> Self {
        self.playability = Some(recorder);
        self
    }
}
