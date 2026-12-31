//! Shared helpers for the router tests: the stub extractor, the request
//! helpers and the fake relay server.

#![allow(dead_code)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::Path;
use axum::http::{Request, StatusCode, header};
use axum::response::Json;
use extractor::ExtractError;
use extractor::Extractor;
use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::music_search::MusicSearchKind;
use model::playlist::Playlist;
use model::search::{ChannelItem, ContentItem, SearchFilter, SearchResult};
use model::streams::{StreamItem, Streams};
use model::video_id::VideoId;
use relay::RelayConfig;
use serde_json::json;
use server::app::app;
use server::server_config::ServerConfig;
use tokio::net::TcpListener;
use tower::ServiceExt;

pub mod accounts;

/// A clip the stub resolves, and the video it resolves to.
pub const STUB_CLIP: &str = "Ugkx71jS31nwsms_Cc65oi7yXF1mILflhhrO";
pub const STUB_CLIPPED_VIDEO: &str = "9bBRJM7ZaaU";

/// A video the stub answers with a title (web playlist tests).
pub const WATCHABLE_VIDEO: &str = "watchable01";
/// The title of [`WATCHABLE_VIDEO`].
pub const WATCHABLE_TITLE: &str = "A watchable stub video";

/// A video the stub refuses guests with an age wall (yt-auth-4 tests).
pub const AGE_WALLED_VIDEO: &str = "ageWalled01";

/// A video the stub refuses guests with the bot check; signed in with good
/// cookies it answers [`BOT_WALLED_TITLE`] (watch-signed-in tests).
pub const BOT_WALLED_VIDEO: &str = "botWalled01";
/// The signed-in title of [`BOT_WALLED_VIDEO`].
pub const BOT_WALLED_TITLE: &str = "A bot-walled stub video";

/// A video whose guest fetch the stub answers as the rate layer does while
/// its guest cutoff is open (`Throttled`); signed in with good cookies it
/// answers [`BOT_WALLED_TITLE`] with one plain audio format and no SABR
/// inputs (fix-guest-cutoff, fix-wall-plain tests).
pub const GUEST_CUT_OFF_VIDEO: &str = "guestCutOff";

/// Like [`GUEST_CUT_OFF_VIDEO`], for the player hand-off test alone
/// (decisions-f2), which counts its signed-in fetches.
pub const HANDOFF_VIDEO: &str = "handOff0001";

/// How often the stub was asked for [`HANDOFF_VIDEO`] signed in.
pub static SIGNED_IN_FETCHES_OF_HANDOFF: AtomicUsize = AtomicUsize::new(0);

/// Like [`GUEST_CUT_OFF_VIDEO`], but the signed-in answer's link names an
/// `expire` far ahead, so it is kept for a resume (fix-resume-refetch).
pub const RESUME_VIDEO: &str = "resumeVid01";

/// How often the stub was asked for [`RESUME_VIDEO`] signed in.
pub static SIGNED_IN_FETCHES_OF_RESUME: AtomicUsize = AtomicUsize::new(0);

/// A video the stub refuses as members-only (lib-1 error reasons).
pub const MEMBERS_ONLY_VIDEO: &str = "membersOnl1";

/// How often the stub was asked for [`AGE_WALLED_VIDEO`] signed in.
pub static SIGNED_IN_FETCHES_OF_WALLED: AtomicUsize = AtomicUsize::new(0);

/// The playback report URLs the stub's signed-in answer for
/// [`BOT_WALLED_VIDEO`] carries (yt-watch-reports).
pub const STUB_PLAYBACK_REPORT: &str =
    "https://www.youtube.com/api/stats/playback?docid=botWalled01&ei=stub&len=100";
pub const STUB_WATCHTIME_REPORT: &str =
    "https://www.youtube.com/api/stats/watchtime?docid=botWalled01&ei=stub&len=100";

/// The reports the stub was asked to send, with the fake `SAPISID` they
/// were sent as.
pub static SENT_WATCH_REPORTS: std::sync::Mutex<Vec<(String, String)>> =
    std::sync::Mutex::new(Vec::new());

/// An extractor that returns `NotFound` for every video (an age wall for
/// [`AGE_WALLED_VIDEO`]), so the `/streams` route tests need no network
/// and no data directory.
pub struct StubExtractor;

impl Extractor for StubExtractor {
    async fn streams(&self, video_id: &VideoId) -> Result<Streams, ExtractError> {
        if video_id.as_str() == AGE_WALLED_VIDEO {
            return Err(ExtractError::unavailable(
                "Sign in to confirm your age".to_owned(),
            ));
        }
        if video_id.as_str() == MEMBERS_ONLY_VIDEO {
            return Err(ExtractError::unavailable(
                "Join this channel to get access to members-only content like this video",
            ));
        }
        if video_id.as_str() == BOT_WALLED_VIDEO {
            return Err(ExtractError::unavailable(
                "Sign in to confirm you're not a bot".to_owned(),
            ));
        }
        if [GUEST_CUT_OFF_VIDEO, HANDOFF_VIDEO, RESUME_VIDEO].contains(&video_id.as_str()) {
            return Err(ExtractError::Throttled);
        }
        if video_id.as_str() == WATCHABLE_VIDEO {
            return Ok(Streams {
                title: Some(WATCHABLE_TITLE.to_owned()),
                uploader: Some("Stub uploader".to_owned()),
                ..Streams::default()
            });
        }
        Err(ExtractError::NotFound)
    }

    /// Records the report instead of sending it.
    async fn send_watch_report(
        &self,
        url: &str,
        _video_id: &VideoId,
        credentials: &model::credentials::Credentials,
    ) -> Result<(), ExtractError> {
        let sapisid = credentials
            .expose_cookie()
            .split(';')
            .find_map(|part| part.trim().strip_prefix("SAPISID="))
            .unwrap_or_default()
            .to_owned();
        SENT_WATCH_REPORTS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((url.to_owned(), sapisid));
        Ok(())
    }

    /// Resolves only [`STUB_CLIP`].
    async fn resolve_clip(&self, clip_id: &str) -> Result<VideoId, ExtractError> {
        if clip_id == STUB_CLIP {
            return Ok(VideoId::try_new(STUB_CLIPPED_VIDEO).expect("a valid video id"));
        }
        Err(ExtractError::NotFound)
    }

    /// Signed-in fetches answer by the (fake) `SAPISID` value: `good`
    /// plays, `expired` is a rejected login, anything else a bot wall.
    async fn streams_with_credentials(
        &self,
        video_id: &VideoId,
        credentials: &model::credentials::Credentials,
    ) -> Result<Streams, ExtractError> {
        if video_id.as_str() == AGE_WALLED_VIDEO {
            SIGNED_IN_FETCHES_OF_WALLED.fetch_add(1, Ordering::SeqCst);
        }
        let cookie = credentials.expose_cookie();
        let cut_off = [GUEST_CUT_OFF_VIDEO, HANDOFF_VIDEO].contains(&video_id.as_str());
        if cookie.contains("SAPISID=good") && video_id.as_str() == HANDOFF_VIDEO {
            SIGNED_IN_FETCHES_OF_HANDOFF.fetch_add(1, Ordering::SeqCst);
        }
        if cookie.contains("SAPISID=good") && video_id.as_str() == RESUME_VIDEO {
            SIGNED_IN_FETCHES_OF_RESUME.fetch_add(1, Ordering::SeqCst);
            return Ok(Streams {
                title: Some(BOT_WALLED_TITLE.to_owned()),
                audio_streams: vec![model::streams::PipedStream {
                    url: Some(
                        "https://www.youtube.com/videoplayback?itag=140&expire=9999999999"
                            .to_owned(),
                    ),
                    mime_type: Some("audio/mp4".to_owned()),
                    codec: Some("mp4a.40.2".to_owned()),
                    itag: 140,
                    bitrate: 128_000,
                    init_start: 0,
                    init_end: 99,
                    index_start: 100,
                    index_end: 200,
                    ..model::streams::PipedStream::default()
                }],
                ..Streams::default()
            });
        }
        if cookie.contains("SAPISID=good") && cut_off {
            Ok(Streams {
                title: Some(BOT_WALLED_TITLE.to_owned()),
                audio_streams: vec![model::streams::PipedStream {
                    url: Some("https://www.youtube.com/videoplayback?itag=140".to_owned()),
                    mime_type: Some("audio/mp4".to_owned()),
                    codec: Some("mp4a.40.2".to_owned()),
                    itag: 140,
                    bitrate: 128_000,
                    init_start: 0,
                    init_end: 99,
                    index_start: 100,
                    index_end: 200,
                    ..model::streams::PipedStream::default()
                }],
                ..Streams::default()
            })
        } else if cookie.contains("SAPISID=good") && video_id.as_str() == BOT_WALLED_VIDEO {
            Ok(Streams {
                title: Some(BOT_WALLED_TITLE.to_owned()),
                watch_reports: Some(model::streams::WatchReportUrls {
                    playback: STUB_PLAYBACK_REPORT.to_owned(),
                    watchtime: STUB_WATCHTIME_REPORT.to_owned(),
                    cpn: "stub-cpn-0123456".to_owned(),
                }),
                ..Streams::default()
            })
        } else if cookie.contains("SAPISID=good") {
            Ok(Streams {
                audio_streams: vec![model::streams::PipedStream::default()],
                ..Streams::default()
            })
        } else if cookie.contains("SAPISID=expired") {
            Err(ExtractError::CredentialsRejected)
        } else {
            Err(ExtractError::unavailable(
                "Sign in to confirm you're not a bot".to_owned(),
            ))
        }
    }

    async fn comments(&self, _video_id: &VideoId) -> Result<CommentsPage, ExtractError> {
        Ok(stub_comments())
    }

    async fn comments_next(
        &self,
        _video_id: &VideoId,
        _nextpage: &str,
    ) -> Result<CommentsPage, ExtractError> {
        Ok(stub_comments_next())
    }

    async fn search(
        &self,
        _query: &str,
        _filter: SearchFilter,
    ) -> Result<SearchResult, ExtractError> {
        Ok(stub_search_page())
    }

    async fn search_next(&self, _token: &str) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::BadNextPage)
    }

    async fn music_search(
        &self,
        query: &str,
        kind: MusicSearchKind,
    ) -> Result<SearchResult, ExtractError> {
        Ok(stub_music_search_page(query, kind))
    }

    async fn music_search_next(&self, token: &str) -> Result<SearchResult, ExtractError> {
        if token == "music" {
            Ok(stub_music_search_next_page())
        } else {
            Err(ExtractError::BadNextPage)
        }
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
        Ok(stub_playlist())
    }

    async fn playlist_next(&self, _id: &str, _nextpage: &str) -> Result<StreamsPage, ExtractError> {
        Ok(stub_playlist_page())
    }
}

/// A small fixed stream with one proxiable https thumbnail.
pub fn stub_stream(thumbnail: &str) -> ContentItem {
    ContentItem::Stream(StreamItem {
        title: Some("A stub video".to_string()),
        thumbnail: Some(thumbnail.to_string()),
        ..StreamItem::default()
    })
}

/// The one-item page the stub's ordinary `search` returns.
pub fn stub_search_page() -> SearchResult {
    SearchResult {
        items: vec![ContentItem::Channel(ChannelItem {
            url: "/channel/stub-search".to_string(),
            r#type: "channel".to_string(),
            name: Some("a stub search page".to_string()),
            ..Default::default()
        })],
        ..Default::default()
    }
}

/// The one-item page the stub's `music_search` returns; the item's name
/// carries the query and the kind's filter so a test can verify what the
/// extractor received.
pub fn stub_music_search_page(query: &str, kind: MusicSearchKind) -> SearchResult {
    SearchResult {
        items: vec![ContentItem::Channel(ChannelItem {
            url: "/channel/stub-music".to_string(),
            r#type: "channel".to_string(),
            name: Some(format!("music {query} {}", kind.as_filter())),
            ..Default::default()
        })],
        ..Default::default()
    }
}

/// The one-item page the stub's `music_search_next` returns for token
/// `"music"`.
pub fn stub_music_search_next_page() -> SearchResult {
    SearchResult {
        items: vec![ContentItem::Channel(ChannelItem {
            url: "/channel/stub-music-next".to_string(),
            r#type: "channel".to_string(),
            name: Some("a stub music nextpage".to_string()),
            ..Default::default()
        })],
        ..Default::default()
    }
}

/// The small fixed playlist the stub extractor returns for `/playlists`.
pub fn stub_playlist() -> Playlist {
    Playlist {
        name: Some("A stub playlist".to_string()),
        thumbnail_url: Some("https://i.ytimg.com/vi/abc/hqdefault.jpg".to_string()),
        description: Some("A stub playlist description".to_string()),
        banner_url: None,
        nextpage: Some("stub-nextpage".to_string()),
        uploader: Some("A stub channel".to_string()),
        uploader_url: Some("/channel/UCx5XG1OV2P6uZZ5FSM9Ttw".to_string()),
        uploader_avatar: Some("https://i.ytimg.com/channel/hqdefault.jpg".to_string()),
        videos: 1,
        related_streams: vec![stub_stream("https://i.ytimg.com/vi/abc/hqdefault.jpg")],
    }
}

/// The small fixed page the stub extractor returns for `/nextpage/playlists`.
pub fn stub_playlist_page() -> StreamsPage {
    StreamsPage {
        nextpage: None,
        related_streams: vec![stub_stream("https://i.ytimg.com/vi/def/hqdefault.jpg")],
    }
}

/// The small fixed comments page the stub extractor returns for `/comments`.
pub fn stub_comments() -> CommentsPage {
    CommentsPage {
        comments: vec![stub_comment(
            "comment-1",
            "https://i.ytimg.com/avatar/a1.jpg",
        )],
        nextpage: Some("stub-comments-nextpage".to_string()),
        disabled: false,
        comment_count: 1,
    }
}

/// The small fixed comments page the stub extractor returns for `/nextpage/comments`.
pub fn stub_comments_next() -> CommentsPage {
    CommentsPage {
        comments: vec![stub_comment(
            "comment-2",
            "https://i.ytimg.com/avatar/a2.jpg",
        )],
        nextpage: None,
        disabled: false,
        comment_count: 1,
    }
}

/// One fixed comment with every field LibreTube reads filled.
pub fn stub_comment(comment_id: &str, thumbnail: &str) -> model::comments::Comment {
    model::comments::Comment {
        author: "A stub author".to_string(),
        thumbnail: thumbnail.to_string(),
        comment_id: comment_id.to_string(),
        comment_text: Some("A stub comment".to_string()),
        commented_time: "1 hour ago".to_string(),
        commentor_url: "/channel/UCx5XG1OV2P6uZZ5FSM9Ttw".to_string(),
        replies_page: Some("stub-replies".to_string()),
        like_count: 3,
        reply_count: 1,
        hearted: false,
        pinned: false,
        verified: true,
        creator_replied: false,
        channel_owner: false,
    }
}

pub async fn get(path: &str) -> axum::http::Response<Body> {
    get_with_relay(path, RelayConfig::default()).await
}

/// Sends `path` to a router whose relay clients use `relay_config` (so the
/// tests can point them at a local fake relay server).
pub async fn get_with_relay(path: &str, relay_config: RelayConfig) -> axum::http::Response<Body> {
    let router = app(&ServerConfig::default(), StubExtractor, relay_config);
    router
        .oneshot(
            Request::builder()
                .uri(path)
                .body(Body::empty())
                .expect("request builds"),
        )
        .await
        .expect("request succeeds")
}

/// Sends `path` to a router whose relay clients use `relay_config` and parses
/// the JSON body into a value, keeping the status.
pub async fn get_json_with_relay(
    path: &str,
    relay_config: RelayConfig,
) -> (StatusCode, serde_json::Value) {
    let response = get_with_relay(path, relay_config).await;
    let status = response.status();
    let body = to_bytes(response.into_body(), 4096)
        .await
        .expect("body reads");
    let value: serde_json::Value = serde_json::from_slice(&body).expect("the body is JSON");
    (status, value)
}

/// Starts `app` on a random loopback port and returns its base URL.
pub async fn serve(app: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("binds a local port");
    let address = listener.local_addr().expect("bound address");
    tokio::spawn(async move {
        axum::serve(listener, app)
            .await
            .expect("the local test server runs");
    });
    format!("http://{address}")
}

/// A fake relay server: its `skipSegments` list has one segment for
/// `dQw4w9WgXcQ`, its `branding` object one entry for the same id.
pub fn relay_server() -> Router {
    Router::new()
        .route(
            "/api/skipSegments/{*_path}",
            axum::routing::get(|_: Path<String>| async move {
                Json(json!([
                    {"videoID": "abc", "segment": [0.0, 1.0], "category": "sponsor"},
                    {"videoID": "dQw4w9WgXcQ", "segment": [5.0, 9.0], "category": "sponsor"},
                ]))
            }),
        )
        .route(
            "/api/branding/{*_path}",
            axum::routing::get(|_: Path<String>| async move {
                Json(json!({
                    "dQw4w9WgXcQ": {
                        "titles": [{"text": "test", "start": 0.0, "end": 2.0}],
                        "thumbnails": [
                            {"timestamp": 5.0, "thumbnail": "ignored", "original": false},
                            {"timestamp": 1.0, "thumbnail": "orig.jpg", "original": true}
                        ],
                        "randomTime": 42.0,
                        "videoDuration": 200.0
                    }
                }))
            }),
        )
}

/// A `RelayConfig` whose relay clients point at `server`.
pub fn relay_config(server: &str) -> RelayConfig {
    RelayConfig {
        sponsorblock_servers: vec![server.to_string()],
        ..RelayConfig::default()
    }
}

/// Sends `get` and parses the JSON body into a value, keeping the status.
pub async fn get_json(path: &str) -> (StatusCode, serde_json::Value) {
    let response = get(path).await;
    let status = response.status();
    let body = to_bytes(response.into_body(), 4096)
        .await
        .expect("body reads");
    let value: serde_json::Value = serde_json::from_slice(&body).expect("the body is JSON");
    (status, value)
}

/// The `Cache-Control` header of a response, if the middleware set one.
pub fn cache_control(response: &axum::http::Response<Body>) -> Option<String> {
    response
        .headers()
        .get(header::CACHE_CONTROL)
        .map(|value| value.to_str().expect("cache-control is utf-8").to_owned())
}

/// An extractor that returns a `Streams` with the given `likes` and `dislikes`;
/// every other method mirrors `StubExtractor`.
pub struct StreamsStubExtractor {
    pub likes: i64,
    pub dislikes: i64,
}

impl Extractor for StreamsStubExtractor {
    async fn streams(&self, _video_id: &VideoId) -> Result<Streams, ExtractError> {
        Ok(Streams {
            likes: self.likes,
            dislikes: self.dislikes,
            // SABR inputs are always present so the streams-route tests fail
            // if the Piped JSON ever leaks them (see
            // `streams_response_never_leaks_sabr_inputs`).
            server_abr_streaming_url: Some(
                "https://sabr.example.invalid/videoplayback?sabr=SECRET".to_owned(),
            ),
            video_playback_ustreamer_config: Some(
                "REDACTED-videoPlaybackUstreamerConfig".to_owned(),
            ),
            audio_streams: vec![model::streams::PipedStream {
                url: Some("https://example.invalid/a.m4a".to_owned()),
                itag: 140,
                last_modified: Some("1766955925572207".to_owned()),
                xtags: Some("lang:en-0".to_owned()),
                ..Default::default()
            }],
            ..Default::default()
        })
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
        Err(ExtractError::BadNextPage)
    }

    async fn music_search(
        &self,
        _query: &str,
        _kind: MusicSearchKind,
    ) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn music_search_next(&self, _token: &str) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::BadNextPage)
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

/// A fake RYD server that always answers `{"rating": rating}` and counts
/// requests in `hits`.
pub fn ryd_server(rating: f64, hits: Arc<AtomicUsize>) -> Router {
    Router::new().route(
        "/votes",
        axum::routing::get(move |_: ()| {
            let hits = Arc::clone(&hits);
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                Json(json!({"rating": rating}))
            }
        }),
    )
}

/// A `RelayConfig` whose RYD client points at `server`.
pub fn ryd_config(server: &str) -> RelayConfig {
    RelayConfig {
        ryd_url: server.to_string(),
        ..RelayConfig::default()
    }
}

/// Sends `path` to a router built with `extractor` and `relay_config`,
/// parsing the JSON body and keeping the status.
pub async fn get_json_with_relay_and_extractor<E>(
    path: &str,
    relay_config: RelayConfig,
    extractor: E,
) -> (StatusCode, serde_json::Value)
where
    E: Extractor + Send + Sync + 'static,
{
    let router = app(&ServerConfig::default(), extractor, relay_config);
    let response = router
        .oneshot(
            Request::builder()
                .uri(path)
                .body(Body::empty())
                .expect("request builds"),
        )
        .await
        .expect("request succeeds");
    let status = response.status();
    let body = to_bytes(response.into_body(), 4096)
        .await
        .expect("body reads");
    let value: serde_json::Value = serde_json::from_slice(&body).expect("the body is JSON");
    (status, value)
}
