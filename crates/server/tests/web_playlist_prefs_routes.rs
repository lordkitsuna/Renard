//! Route tests for the per-playlist remember-positions toggle of phase 5h-1:
//! the prefs form on the playlist page, the CSRF-protected form post, and the
//! watch page's `data-no-history` player slot. The no-database responses need
//! no test database; the signed-in responses use it and are marked ignored.

mod common;

use auth::hash_token;
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode, header};
use db::TestDb;
use extractor::{ExtractError, Extractor};
use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::music_search::MusicSearchKind;
use model::playlist::Playlist;
use model::search::{ContentItem, SearchFilter, SearchResult};
use model::streams::{StreamItem, Streams};
use model::video_id::VideoId;
use relay::RelayConfig;
use server::app::app;
use server::app::app_with_database;
use server::server_config::ServerConfig;
use tower::ServiceExt;

use common::accounts::{NOT_ENABLED, register, registration_app};

const ID: &str = "aaaaaaaaaaa";
const PLAYLIST_ID: &str = "PL123";
const CROSS_SITE: &str = "Cross-site request rejected.";
const INVALID_CSRF: &str = "Invalid CSRF token.";
const INVALID_REQUEST: &str = "Invalid request sent.";
const CORRECT_LOGIN: &str = "username=alice&password=correct+horse+battery";

/// An extractor that serves one playlist and one video, so the playlist page
/// and watch page tests need no network and no data directory.
struct PrefsTestExtractor;

impl Extractor for PrefsTestExtractor {
    async fn streams(&self, video_id: &VideoId) -> Result<Streams, ExtractError> {
        if video_id.as_str() == ID {
            Ok(Streams::default())
        } else {
            Err(ExtractError::NotFound)
        }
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

    async fn playlist(&self, id: &str) -> Result<Playlist, ExtractError> {
        if id == PLAYLIST_ID {
            Ok(Playlist {
                name: Some("Test playlist".to_string()),
                related_streams: vec![
                    ContentItem::Stream(StreamItem {
                        url: Some("/watch?v=First-video".to_string()),
                        title: Some("First video".to_string()),
                        ..Default::default()
                    }),
                    ContentItem::Stream(StreamItem {
                        url: Some("/watch?v=Second-video".to_string()),
                        title: Some("Second video".to_string()),
                        ..Default::default()
                    }),
                ],
                ..Default::default()
            })
        } else {
            Err(ExtractError::NotFound)
        }
    }

    async fn playlist_next(&self, _id: &str, _token: &str) -> Result<StreamsPage, ExtractError> {
        Err(ExtractError::BadNextPage)
    }
}

/// The router without a database.
fn router() -> Router {
    app(
        &ServerConfig::default(),
        reqwest::Client::new(),
        PrefsTestExtractor,
        RelayConfig::default(),
    )
}

/// The router with a database.
fn db_app(test_db: &TestDb) -> Router {
    app_with_database(
        &ServerConfig::default(),
        reqwest::Client::new(),
        PrefsTestExtractor,
        RelayConfig::default(),
        Some(test_db.db().clone()),
    )
}

/// Send one request and return its status, headers and body text.
async fn send(
    router: Router,
    method: &str,
    path: &str,
    origin: Option<&str>,
    cookie: Option<&str>,
    body: &str,
) -> (StatusCode, HeaderMap, String) {
    let mut builder = Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, "localhost");
    if let Some(origin) = origin {
        builder = builder.header(header::ORIGIN, origin);
    }
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
    }
    let request = builder
        .body(Body::from(body.to_string()))
        .expect("the request builds");
    let response = router.oneshot(request).await.expect("the request succeeds");
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("the body reads");
    (
        status,
        headers,
        String::from_utf8_lossy(&bytes).into_owned(),
    )
}

/// The Location header of the response.
fn location(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::LOCATION)
        .and_then(|value| value.to_str().ok())
        .map(ToOwned::to_owned)
}

/// The value of the session cookie the response sets, if any.
fn set_cookie_token(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(header::SET_COOKIE)
        .into_iter()
        .filter_map(|value| value.to_str().ok())
        .find_map(|cookie| {
            cookie
                .split(';')
                .next()
                .and_then(|pair| pair.strip_prefix("rp_session="))
                .map(ToOwned::to_owned)
        })
}

/// The CSRF token of a session cookie value.
fn csrf_of(token: &str) -> String {
    let digest = hash_token(&format!("rustpiped-csrf-v1:{token}"));
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

/// Log in as `alice` and return the session cookie value.
async fn ui_login(router: Router) -> String {
    let (_status, headers, _body) = send(
        router,
        "POST",
        "/ui/login",
        Some("http://localhost"),
        None,
        CORRECT_LOGIN,
    )
    .await;
    set_cookie_token(&headers).expect("a session cookie is set")
}

#[tokio::test]
async fn playlist_prefs_post_without_database_is_404() {
    let (status, _headers, body) = send(
        router(),
        "POST",
        "/ui/playlist/PL123/prefs",
        Some("http://localhost"),
        None,
        "remember=0",
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "no database: {body}");
    assert!(
        body.contains(NOT_ENABLED),
        "the not-enabled message: {body}"
    );
}

#[tokio::test]
async fn playlist_page_without_session_has_no_prefs_form() {
    let test_db = TestDb::new().await;
    let (status, _headers, body) = send(
        db_app(&test_db),
        "GET",
        "/ui/playlist/PL123",
        None,
        None,
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        !body.contains("playlist-prefs"),
        "no prefs form without a session: {body}"
    );
    assert!(
        !body.contains("Don't remember playback positions"),
        "no toggle label without a session: {body}"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
async fn playlist_item_links_carry_list_param() {
    let (status, _headers, body) =
        send(router(), "GET", "/ui/playlist/PL123", None, None, "").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains(&format!("/ui/watch?v=First-video&amp;list={PLAYLIST_ID}")),
        "first item carries the list parameter: {body}"
    );
    assert!(
        body.contains(&format!("/ui/watch?v=Second-video&amp;list={PLAYLIST_ID}")),
        "second item carries the list parameter: {body}"
    );
}

#[tokio::test]
async fn watch_page_ignores_invalid_list_param() {
    let (status, _headers, body) = send(
        router(),
        "GET",
        &format!("/ui/watch?v={ID}&list=x"),
        None,
        None,
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        !body.contains("data-no-history"),
        "an invalid list id never switches history off: {body}"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn playlist_prefs_requires_csrf_403() {
    let test_db = TestDb::new().await;
    register(registration_app(&test_db), "alice").await;
    let router = db_app(&test_db);
    let token = ui_login(router.clone()).await;
    let (status, _headers, body) = send(
        router.clone(),
        "POST",
        "/ui/playlist/PL123/prefs",
        Some("http://localhost"),
        Some(&format!("rp_session={token}")),
        "remember=0&csrf=wrong-token",
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "a wrong token: {body}");
    assert!(
        body.contains(INVALID_CSRF),
        "the body carries the CSRF message: {body}"
    );
    let (status, _headers, body) = send(
        router.clone(),
        "POST",
        "/ui/playlist/PL123/prefs",
        Some("http://localhost"),
        Some(&format!("rp_session={token}")),
        "remember=0",
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "a missing token: {body}");
    assert!(
        body.contains(INVALID_CSRF),
        "the body carries the CSRF message: {body}"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn playlist_prefs_rejects_foreign_origin_403() {
    let test_db = TestDb::new().await;
    register(registration_app(&test_db), "alice").await;
    let router = db_app(&test_db);
    let token = ui_login(router.clone()).await;
    let (status, _headers, body) = send(
        router.clone(),
        "POST",
        "/ui/playlist/PL123/prefs",
        Some("http://evil.example"),
        Some(&format!("rp_session={token}")),
        &format!("remember=0&csrf={}", csrf_of(&token)),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "a foreign origin: {body}");
    assert!(
        body.contains(CROSS_SITE),
        "the body carries the cross-site message: {body}"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn playlist_prefs_without_session_redirects_to_login() {
    let test_db = TestDb::new().await;
    let router = db_app(&test_db);
    let (status, headers, _body) = send(
        router,
        "POST",
        "/ui/playlist/PL123/prefs",
        Some("http://localhost"),
        None,
        "remember=0",
    )
    .await;
    assert!(status.is_redirection(), "redirects: {status}");
    let location = location(&headers).expect("a Location header is set");
    assert!(
        location.starts_with("/ui/login"),
        "redirects to the login page: {location}"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn playlist_prefs_invalid_remember_400() {
    let test_db = TestDb::new().await;
    register(registration_app(&test_db), "alice").await;
    let router = db_app(&test_db);
    let token = ui_login(router.clone()).await;
    let (status, _headers, body) = send(
        router.clone(),
        "POST",
        "/ui/playlist/PL123/prefs",
        Some("http://localhost"),
        Some(&format!("rp_session={token}")),
        &format!("remember=2&csrf={}", csrf_of(&token)),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "remember=2: {body}");
    assert!(
        body.contains(INVALID_REQUEST),
        "the body carries the invalid-request message: {body}"
    );
    let (status, _headers, body) = send(
        router.clone(),
        "POST",
        "/ui/playlist/PL123/prefs",
        Some("http://localhost"),
        Some(&format!("rp_session={token}")),
        &format!("csrf={}", csrf_of(&token)),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "a missing remember value: {body}"
    );
    assert!(
        body.contains(INVALID_REQUEST),
        "the body carries the invalid-request message: {body}"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn playlist_prefs_round_trip_shows_state() {
    let test_db = TestDb::new().await;
    register(registration_app(&test_db), "alice").await;
    let router = db_app(&test_db);
    let token = ui_login(router.clone()).await;
    let (status, headers, _body) = send(
        router.clone(),
        "POST",
        "/ui/playlist/PL123/prefs",
        Some("http://localhost"),
        Some(&format!("rp_session={token}")),
        &format!("remember=0&csrf={}", csrf_of(&token)),
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER, "redirects after the post");
    assert_eq!(
        location(&headers),
        Some(format!("/ui/playlist/{PLAYLIST_ID}")),
        "redirects back to the playlist page"
    );
    let (status, _headers, body) = send(
        router,
        "GET",
        "/ui/playlist/PL123",
        None,
        Some(&format!("rp_session={token}")),
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains("class=\"playlist-prefs\""),
        "the prefs form is shown to the signed-in viewer: {body}"
    );
    assert!(
        body.contains("checked"),
        "the checkbox reflects the stored opt-out: {body}"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn watch_page_with_remember_off_has_no_history_attrs() {
    let test_db = TestDb::new().await;
    register(registration_app(&test_db), "alice").await;
    let router = db_app(&test_db);
    let token = ui_login(router.clone()).await;
    let (status, _headers, body) = send(
        router.clone(),
        "POST",
        "/ui/playlist/PL123/prefs",
        Some("http://localhost"),
        Some(&format!("rp_session={token}")),
        &format!("remember=0&csrf={}", csrf_of(&token)),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::SEE_OTHER,
        "the opt-out is stored: {body}"
    );
    let (status, _headers, body) = send(
        router,
        "GET",
        &format!("/ui/watch?v={ID}&list={PLAYLIST_ID}"),
        None,
        Some(&format!("rp_session={token}")),
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains("data-no-history=\"1\""),
        "the player slot carries the no-history flag: {body}"
    );
    assert!(
        !body.contains("data-history-csrf"),
        "no history endpoint attributes: {body}"
    );
    assert!(
        !body.contains("data-history-url"),
        "no history endpoint attributes: {body}"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn watch_page_with_remember_on_keeps_history_attrs() {
    let test_db = TestDb::new().await;
    register(registration_app(&test_db), "alice").await;
    let router = db_app(&test_db);
    let token = ui_login(router.clone()).await;
    let (status, _headers, body) = send(
        router,
        "GET",
        &format!("/ui/watch?v={ID}&list={PLAYLIST_ID}"),
        None,
        Some(&format!("rp_session={token}")),
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains("data-history-csrf"),
        "the player slot keeps the history attributes: {body}"
    );
    assert!(
        !body.contains("data-no-history"),
        "no no-history flag by default: {body}"
    );
    test_db.drop_schema().await;
}
