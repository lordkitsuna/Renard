//! A SABR open survives the client that started it (sabr-ladder-1): the
//! web player gives up on a manifest after 10 s and asks again, and on a
//! fresh data dir the first open took ~15 s; each cancelled open started
//! over, so the first SABR video never played. The open now runs in its
//! own task and the retry gets its stream. No network: the fresh fetch is
//! a slow stub, and the session's upstream is unroutable.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use extractor::{ExtractError, Extractor};
use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::music_search::MusicSearchKind;
use model::playlist::Playlist;
use model::search::{SearchFilter, SearchResult};
use model::streams::{PipedStream, Streams};
use model::video_id::VideoId;
use sabr::TableLimits;

use api::{AccountsSettings, ApiState, ChannelFeedCache, SabrServe};
use relay::RelayConfig;
use tower::ServiceExt;

const ID: &str = "aaaaaaaaaaa";

/// How long the stub's fresh fetch takes: longer than the client waits.
const FRESH_DELAY: Duration = Duration::from_millis(400);

/// A SABR-only video whose fresh player answer is slow; counts the
/// fresh fetches.
struct SlowFreshExtractor {
    fresh_calls: AtomicUsize,
}

fn sabr_only() -> Streams {
    Streams {
        title: Some("SABR only".to_string()),
        duration: 10,
        // Unroutable on purpose: the session fails later, after the open.
        server_abr_streaming_url: Some("https://127.0.0.1:9/videoplayback".to_string()),
        video_playback_ustreamer_config: Some("Cg==".to_string()),
        ..Streams::default()
    }
}

impl Extractor for SlowFreshExtractor {
    async fn streams(&self, _video_id: &VideoId) -> Result<Streams, ExtractError> {
        Ok(sabr_only())
    }

    async fn streams_fresh(&self, _video_id: &VideoId) -> Result<Streams, ExtractError> {
        self.fresh_calls.fetch_add(1, Ordering::SeqCst);
        tokio::time::sleep(FRESH_DELAY).await;
        let mut streams = sabr_only();
        streams.video_streams = vec![PipedStream {
            mime_type: Some("video/mp4".into()),
            codec: Some("avc1.640028".into()),
            video_only: true,
            itag: 137,
            bitrate: 1_000_000,
            width: 1_280,
            height: 720,
            fps: 30,
            last_modified: Some("1700".to_string()),
            ..Default::default()
        }];
        Ok(streams)
    }

    async fn comments(&self, _video_id: &VideoId) -> Result<CommentsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn comments_next(
        &self,
        _video_id: &VideoId,
        _nextpage: &str,
    ) -> Result<CommentsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn search(
        &self,
        _query: &str,
        _filter: SearchFilter,
    ) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn search_next(&self, _token: &str) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn music_search(
        &self,
        _query: &str,
        _kind: MusicSearchKind,
    ) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn music_search_next(&self, _token: &str) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn suggestions(&self, _query: &str) -> Result<Vec<String>, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel(&self, _id: &str) -> Result<Channel, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_by_name(&self, _name: &str) -> Result<Channel, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_next(&self, _id: &str, _nextpage: &str) -> Result<StreamsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_tab(
        &self,
        _data: &str,
        _nextpage: Option<&str>,
    ) -> Result<ChannelTabPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn playlist(&self, _id: &str) -> Result<Playlist, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn playlist_next(&self, _id: &str, _nextpage: &str) -> Result<StreamsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }
}

fn state(extractor: Arc<SlowFreshExtractor>) -> ApiState<SlowFreshExtractor> {
    let relay_config = RelayConfig::default();
    ApiState {
        extractor,
        public_url_proxy_base: "https://example.com/proxy".to_string(),
        public_url: "https://example.com".to_string(),
        hash_secret: Some("test-secret".to_string()),
        sponsorblock: Arc::new(relay::SponsorBlockClient::new(relay_config.clone())),
        dearrow: Arc::new(relay::DeArrowClient::new(relay_config.clone())),
        ryd: Arc::new(relay::RydClient::new(relay_config.clone())),
        max_dearrow_ids: relay_config.max_dearrow_ids,
        limits: api::InboundLimits::new(api::LimitsConfig::default()),
        login_limiter: Arc::new(api::LoginLimiter::default()),
        chat_hub: api::ChatHub::new(),
        youtube_chat_hub: api::ChatHub::youtube(),
        chat_assets: api::ChatAssetsCache::empty(),
        vod_chat: Arc::new(api::TwitchVodChat::new(Arc::new(api::TwitchSource::web()))),
        vod_chat_cache: api::VodChatCache::new(),
        twitch_send: None,
        twitch_links: api::TwitchLinkStore::new(),
        send_limiter: Arc::new(api::SendLimiter::new()),
        client_caps: api::ClientCaps::default(),
        youtube_cookies: api::YouTubeCookies::disabled(),
        twitch_sessions: api::TwitchSessions::disabled(),
        sabr: Arc::new(SabrServe::new(
            TableLimits {
                max_streams_total: 8,
                max_streams_per_user: 4,
                max_guest_streams: 8,
                idle_timeout: std::time::Duration::from_secs(120),
            },
            false,
            extractor::SabrPlayerClient::Ios,
        )),
        db: None,
        accounts: AccountsSettings {
            registration_enabled: false,
            session_ttl_secs: 86_400,
        },
        feed_cache: ChannelFeedCache::new(),
        twitch: Arc::new(api::TwitchSource::web()),
    }
}

fn manifest_request() -> Request<Body> {
    Request::builder()
        .uri(format!("/x/dash/{ID}.mpd"))
        .body(Body::empty())
        .expect("the request builds")
}

#[tokio::test]
async fn a_dropped_manifest_request_does_not_cancel_the_open() {
    let extractor = Arc::new(SlowFreshExtractor {
        fresh_calls: AtomicUsize::new(0),
    });
    let router = api::router(state(Arc::clone(&extractor)));
    // The client gives up long before the fresh fetch is done.
    let first = tokio::time::timeout(
        Duration::from_millis(100),
        router.clone().oneshot(manifest_request()),
    )
    .await;
    assert!(first.is_err(), "the first request is dropped mid-open");
    // Its retry gets the stream the first open made.
    let response = router
        .oneshot(manifest_request())
        .await
        .expect("the request runs");
    let status = response.status();
    assert_eq!(
        extractor.fresh_calls.load(Ordering::SeqCst),
        1,
        "the retry reuses the open the dropped request started (status {status})"
    );
    assert_ne!(
        status,
        StatusCode::NOT_FOUND,
        "the retry found the opened stream"
    );
}
