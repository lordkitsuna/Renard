use std::future::Future;
use std::sync::Arc;

use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::credentials::Credentials;
use model::music_search::MusicSearchKind;
use model::playlist::Playlist;
use model::search::{SearchFilter, SearchResult};
use model::streams::Streams;
use model::video_id::VideoId;

use crate::cached_extractor::cache_keys::{ChannelNextKey, ChannelTabKey, SearchKey};
use crate::cached_extractor::cache_store::CachedExtractor;
use crate::extract_error::ExtractError;
use crate::extractor::Extractor;
use crate::rusty_pipe_extractor::SabrPlayerClient;

impl<E: Extractor + Send + Sync + 'static> Extractor for CachedExtractor<E> {
    /// Fetches `GET /streams/{videoId}`, cached per video id.
    fn streams(
        &self,
        video_id: &VideoId,
    ) -> impl Future<Output = Result<Streams, ExtractError>> + Send {
        let fresh = &self.streams;
        let stale = &self.streams_stale;
        let inner = &self.inner;
        let config = &self.config;
        let persistent = self.persistent.clone();
        let recorder = self.playability.clone();
        async move {
            let key = video_id.clone();
            let l2_key = video_id.as_str();
            let persistent_ref = persistent.as_ref();
            let upstream = || {
                let key = key.clone();
                let recorder = recorder.clone();
                async move {
                    let result = inner.streams(&key).await;
                    if let (Some(recorder), Some(playability)) =
                        (recorder, super::playability::Playability::of(&result))
                    {
                        recorder.record(&key, playability);
                    }
                    result
                }
            };
            let fetch = super::persistent::fetch_with_persistent(
                persistent_ref,
                super::persistent::KIND_STREAM,
                l2_key,
                config.streams_ttl,
                upstream(),
            );
            let mut result =
                super::stale::fetch_or_stale(fresh, stale, key.clone(), Box::pin(fetch)).await;
            // fix-stream-age: a cached answer (memory, stale or a database
            // row) whose media links have died is fetched again, never
            // served: the player would only get 403s.
            let alive = |streams: &Streams| {
                super::link_expiry::links_alive(streams, super::link_expiry::now_secs())
            };
            if result.as_ref().is_ok_and(|streams| !alive(streams)) {
                fresh.invalidate(&key).await;
                stale.invalidate(&key).await;
                result = upstream().await;
                if let Ok(streams) = &result {
                    let shared = Arc::new(streams.clone());
                    fresh.insert(key.clone(), Arc::clone(&shared)).await;
                    stale.insert(key.clone(), shared).await;
                    if let Some(persistent) = persistent_ref {
                        super::persistent::persist(
                            persistent,
                            super::persistent::KIND_STREAM,
                            l2_key,
                            streams,
                        );
                    }
                }
            }
            super::persistent::fallback_where(
                result,
                persistent_ref,
                super::persistent::KIND_STREAM,
                l2_key,
                alive,
            )
            .await
        }
    }

    /// Never cached: the SABR inputs are `serde(skip)` fields, so a cached
    /// payload could not carry them; every call re-reads through the inner
    /// extractor.
    fn streams_fresh(
        &self,
        video_id: &VideoId,
    ) -> impl Future<Output = Result<Streams, ExtractError>> + Send {
        let inner = &self.inner;
        async move { inner.streams_fresh(video_id).await }
    }

    /// Skips the cache (lib-6's live check); the answer is not stored
    /// either, so ordinary channel-tab reads keep their own lifetime.
    fn channel_tab_fresh(
        &self,
        data: &str,
        nextpage: Option<&str>,
    ) -> impl Future<Output = Result<ChannelTabPage, ExtractError>> + Send {
        self.inner.channel_tab_fresh(data, nextpage)
    }

    /// Never cached, in either direction: a signed-in user's payload must
    /// not be served to anyone else, and the shared anonymous entry is not
    /// this user's answer (yt-auth-1).
    fn streams_with_credentials(
        &self,
        video_id: &VideoId,
        credentials: &Credentials,
    ) -> impl Future<Output = Result<Streams, ExtractError>> + Send {
        self.inner.streams_with_credentials(video_id, credentials)
    }

    /// Never cached: a report is sent every time.
    fn send_watch_report(
        &self,
        url: &str,
        video_id: &VideoId,
        credentials: &Credentials,
    ) -> impl Future<Output = Result<(), ExtractError>> + Send {
        self.inner.send_watch_report(url, video_id, credentials)
    }

    /// Fetches the first comments page, cached per video id.
    fn comments(
        &self,
        video_id: &VideoId,
    ) -> impl Future<Output = Result<CommentsPage, ExtractError>> + Send {
        let fresh = &self.comments;
        let stale = &self.comments_stale;
        let inner = &self.inner;
        async move {
            let key = video_id.clone();
            let key2 = key.clone();
            let fetch = async move { inner.comments(&key2).await };
            super::stale::fetch_or_stale(fresh, stale, key, Box::pin(fetch)).await
        }
    }

    /// Fetches the next comments page, cached per video id and token.
    fn comments_next(
        &self,
        video_id: &VideoId,
        nextpage: &str,
    ) -> impl Future<Output = Result<CommentsPage, ExtractError>> + Send {
        let fresh = &self.comments_next;
        let stale = &self.comments_next_stale;
        let inner = &self.inner;
        async move {
            let key = ChannelNextKey {
                id: video_id.as_str().to_owned(),
                nextpage: nextpage.to_owned(),
            };
            let fetch = async move { inner.comments_next(video_id, nextpage).await };
            super::stale::fetch_or_stale(fresh, stale, key, Box::pin(fetch)).await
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
            super::stale::fetch_or_stale(fresh, stale, key, Box::pin(fetch)).await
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
            super::stale::fetch_or_stale(fresh, stale, key, Box::pin(fetch)).await
        }
    }

    /// Fetches the first page of a music search of the given `kind`,
    /// cached per kind and query.
    fn music_search(
        &self,
        query: &str,
        kind: MusicSearchKind,
    ) -> impl Future<Output = Result<SearchResult, ExtractError>> + Send {
        let fresh = &self.music_search;
        let stale = &self.music_search_stale;
        let inner = &self.inner;
        async move {
            let key = format!("music:{}:{}", kind.as_filter(), query);
            let query2 = query.to_owned();
            let fetch = async move { inner.music_search(&query2, kind).await };
            super::stale::fetch_or_stale(fresh, stale, key, Box::pin(fetch)).await
        }
    }

    /// Fetches the next music search page encoded in `nextpage`,
    /// cached per token.
    fn music_search_next(
        &self,
        nextpage: &str,
    ) -> impl Future<Output = Result<SearchResult, ExtractError>> + Send {
        let fresh = &self.music_search_next;
        let stale = &self.music_search_next_stale;
        let inner = &self.inner;
        async move {
            let key = format!("music:{}", nextpage);
            let nextpage2 = nextpage.to_owned();
            let fetch = async move { inner.music_search_next(&nextpage2).await };
            super::stale::fetch_or_stale(fresh, stale, key, Box::pin(fetch)).await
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
            super::stale::fetch_or_stale(fresh, stale, key, Box::pin(fetch)).await
        }
    }

    /// Fetches a channel, cached per id.
    fn channel(&self, id: &str) -> impl Future<Output = Result<Channel, ExtractError>> + Send {
        let fresh = &self.channel;
        let stale = &self.channel_stale;
        let inner = &self.inner;
        let config = &self.config;
        let persistent = self.persistent.clone();
        async move {
            let key = id.to_owned();
            let key2 = key.clone();
            let l2_key = id;
            let persistent_ref = persistent.as_ref();
            let fetch = async move {
                super::persistent::fetch_with_persistent(
                    persistent_ref,
                    super::persistent::KIND_CHANNEL,
                    l2_key,
                    config.channel_ttl,
                    async move { inner.channel(&key2).await },
                )
                .await
            };
            let result = super::stale::fetch_or_stale(fresh, stale, key, Box::pin(fetch)).await;
            super::persistent::fallback_or_error(
                result,
                persistent_ref,
                super::persistent::KIND_CHANNEL,
                l2_key,
            )
            .await
        }
    }

    /// Fetches a channel by name or handle, cached per name.
    fn channel_by_name(
        &self,
        name: &str,
    ) -> impl Future<Output = Result<Channel, ExtractError>> + Send {
        let fresh = &self.channel_by_name;
        let stale = &self.channel_by_name_stale;
        let by_id = &self.channel;
        let by_id_stale = &self.channel_stale;
        let inner = &self.inner;
        let config = &self.config;
        let persistent = self.persistent.clone();
        async move {
            let key = name.to_owned();
            let key2 = key.clone();
            let l2_key = name;
            let persistent_ref = persistent.as_ref();
            let upstream = async move {
                let result = inner.channel_by_name(&key2).await;
                // The upstream answer is the channel's own page: keep it
                // under its id too, so the `/channel/{id}` a handle
                // redirects to is not fetched from YouTube a second time.
                if let Ok(channel) = &result
                    && let Some(id) = &channel.id
                {
                    let shared = Arc::new(channel.clone());
                    by_id.insert(id.clone(), Arc::clone(&shared)).await;
                    by_id_stale.insert(id.clone(), shared).await;
                }
                result
            };
            let fetch = async move {
                super::persistent::fetch_with_persistent(
                    persistent_ref,
                    super::persistent::KIND_CHANNEL_BY_NAME,
                    l2_key,
                    config.channel_by_name_ttl,
                    upstream,
                )
                .await
            };
            let result = super::stale::fetch_or_stale(fresh, stale, key, Box::pin(fetch)).await;
            super::persistent::fallback_or_error(
                result,
                persistent_ref,
                super::persistent::KIND_CHANNEL_BY_NAME,
                l2_key,
            )
            .await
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
            super::stale::fetch_or_stale(fresh, stale, key, Box::pin(fetch)).await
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
            super::stale::fetch_or_stale(fresh, stale, key, Box::pin(fetch)).await
        }
    }

    /// Fetches a playlist, cached per id.
    fn playlist(&self, id: &str) -> impl Future<Output = Result<Playlist, ExtractError>> + Send {
        let fresh = &self.playlist;
        let stale = &self.playlist_stale;
        let inner = &self.inner;
        let config = &self.config;
        let persistent = self.persistent.clone();
        async move {
            let key = id.to_owned();
            let key2 = key.clone();
            let l2_key = id;
            let persistent_ref = persistent.as_ref();
            let fetch = async move {
                super::persistent::fetch_with_persistent(
                    persistent_ref,
                    super::persistent::KIND_PLAYLIST,
                    l2_key,
                    config.playlist_ttl,
                    async move { inner.playlist(&key2).await },
                )
                .await
            };
            let result = super::stale::fetch_or_stale(fresh, stale, key, Box::pin(fetch)).await;
            super::persistent::fallback_or_error(
                result,
                persistent_ref,
                super::persistent::KIND_PLAYLIST,
                l2_key,
            )
            .await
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
            super::stale::fetch_or_stale(fresh, stale, key, Box::pin(fetch)).await
        }
    }

    /// Not cached here: the clip → video mapping never changes, and the
    /// route answers it `immutable`, so HTTP caches hold it instead.
    fn resolve_clip(
        &self,
        clip_id: &str,
    ) -> impl Future<Output = Result<VideoId, ExtractError>> + Send {
        self.inner.resolve_clip(clip_id)
    }

    fn sabr_player_client(&self) -> SabrPlayerClient {
        self.inner.sabr_player_client()
    }

    fn live_client_version(&self, client: SabrPlayerClient) -> Option<String> {
        self.inner.live_client_version(client)
    }

    fn fresh_po_token(
        &self,
        video_id: &VideoId,
    ) -> impl Future<Output = Option<model::streams::PoToken>> + Send {
        self.inner.fresh_po_token(video_id)
    }

    fn sabr_untrusted(&self) -> bool {
        self.inner.sabr_untrusted()
    }

    fn guest_flagged(&self) -> bool {
        self.inner.guest_flagged()
    }

    fn note_guest_sabr(&self) {
        self.inner.note_guest_sabr();
    }
}
