//! The Piped compatibility routes: `/c/{name}`, `/registered/badge`,
//! `/opensearch/suggestions`, the OPTIONS preflight answer and the
//! `registrationDisabled` setting of `/config`. Upstream behaviour was
//! quoted into `.agent-tmp/7a-upstream.md`.

mod common;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use db::TestDb;
use extractor::ExtractError;
use extractor::Extractor;
use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::music_search::MusicSearchKind;
use model::playlist::Playlist;
use model::search::{SearchFilter, SearchResult};
use model::streams::Streams;
use model::video_id::VideoId;
use relay::RelayConfig;
use server::app::app;
use server::server_config::ServerConfig;
use tower::ServiceExt;

/// A local stub: like the shared `StubExtractor`, except `channel_by_name`
/// knows the name "channel" and `suggestions` returns two fixed entries.
struct CompatStubExtractor;

const STUB_CHANNEL_ID: &str = "UCuAXFkgsw1L7xaCfnd5JJOw";

fn stub_channel() -> Channel {
    Channel {
        id: Some(STUB_CHANNEL_ID.to_string()),
        name: Some("Channel Name".to_string()),
        avatar_url: None,
        banner_url: None,
        description: None,
        nextpage: None,
        subscriber_count: -1,
        verified: false,
        related_streams: Vec::new(),
        tabs: Vec::new(),
    }
}

impl Extractor for CompatStubExtractor {
    async fn streams(&self, video_id: &VideoId) -> Result<Streams, ExtractError> {
        common::StubExtractor.streams(video_id).await
    }

    async fn comments(&self, video_id: &VideoId) -> Result<CommentsPage, ExtractError> {
        common::StubExtractor.comments(video_id).await
    }

    async fn comments_next(
        &self,
        video_id: &VideoId,
        nextpage: &str,
    ) -> Result<CommentsPage, ExtractError> {
        common::StubExtractor
            .comments_next(video_id, nextpage)
            .await
    }

    async fn search(
        &self,
        query: &str,
        filter: SearchFilter,
    ) -> Result<SearchResult, ExtractError> {
        common::StubExtractor.search(query, filter).await
    }

    async fn search_next(&self, token: &str) -> Result<SearchResult, ExtractError> {
        common::StubExtractor.search_next(token).await
    }

    async fn music_search(
        &self,
        query: &str,
        kind: MusicSearchKind,
    ) -> Result<SearchResult, ExtractError> {
        common::StubExtractor.music_search(query, kind).await
    }

    async fn music_search_next(&self, token: &str) -> Result<SearchResult, ExtractError> {
        common::StubExtractor.music_search_next(token).await
    }

    async fn suggestions(&self, query: &str) -> Result<Vec<String>, ExtractError> {
        Ok(vec![format!("{query}-a"), format!("{query}-b")])
    }

    async fn channel(&self, id: &str) -> Result<Channel, ExtractError> {
        common::StubExtractor.channel(id).await
    }

    async fn channel_by_name(&self, name: &str) -> Result<Channel, ExtractError> {
        if name == "channel" {
            Ok(stub_channel())
        } else {
            Err(ExtractError::NotFound)
        }
    }

    async fn channel_next(&self, id: &str, nextpage: &str) -> Result<StreamsPage, ExtractError> {
        common::StubExtractor.channel_next(id, nextpage).await
    }

    async fn channel_tab(
        &self,
        data: &str,
        nextpage: Option<&str>,
    ) -> Result<ChannelTabPage, ExtractError> {
        common::StubExtractor.channel_tab(data, nextpage).await
    }

    async fn playlist(&self, id: &str) -> Result<Playlist, ExtractError> {
        if id == "notfound" {
            return Err(ExtractError::NotFound);
        }
        common::StubExtractor.playlist(id).await
    }

    async fn playlist_next(&self, id: &str, nextpage: &str) -> Result<StreamsPage, ExtractError> {
        common::StubExtractor.playlist_next(id, nextpage).await
    }
}

/// The body of `response` as a UTF-8 string.
async fn body_of(response: axum::http::Response<Body>) -> (StatusCode, String) {
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 4096)
        .await
        .expect("body reads");
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

/// Sends `method` to the stub router without a database and returns the
/// response, adding an `Accept` header when given.
async fn send(method: &str, path: &str, accept: Option<&str>) -> axum::http::Response<Body> {
    let router = app(
        &ServerConfig::default(),
        CompatStubExtractor,
        RelayConfig::default(),
    );
    let mut builder = Request::builder().method(method).uri(path);
    if let Some(accept) = accept {
        builder = builder.header(header::ACCEPT, accept);
    }
    router
        .oneshot(builder.body(Body::empty()).expect("request builds"))
        .await
        .expect("request succeeds")
}

/// The parsed JSON body of `response`, keeping the status.
async fn json_of(response: axum::http::Response<Body>) -> (StatusCode, serde_json::Value) {
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 4096)
        .await
        .expect("body reads");
    let value: serde_json::Value = serde_json::from_slice(&bytes).expect("the body is JSON");
    (status, value)
}

#[tokio::test]
async fn c_name_behaves_like_upstream() {
    let (status, value) = json_of(send("GET", "/c/channel", None).await).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value["id"], STUB_CHANNEL_ID);
    assert_eq!(value["name"], "Channel Name");
}

#[tokio::test]
async fn c_name_success_has_upstream_cache_control() {
    let response = send("GET", "/c/channel", None).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(header::CACHE_CONTROL)
            .and_then(|value| value.to_str().ok())
            .expect("a cache control header is set on success"),
        "public, max-age=600"
    );
}

#[tokio::test]
async fn c_name_unknown_is_error() {
    let (status, value) = json_of(send("GET", "/c/nobody", None).await).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(value["error"], "not_found");
}

#[tokio::test]
async fn c_name_html_accept_redirects_to_ui() {
    let response = send("GET", "/c/channel", Some("text/html")).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        response
            .headers()
            .get(header::LOCATION)
            .map(|v| v.to_str().ok().map(|s| s.to_string())),
        Some(Some(format!("/ui/channel/{STUB_CHANNEL_ID}")))
    );
}

#[tokio::test]
async fn registered_badge_without_database() {
    let (status, value) = json_of(send("GET", "/registered/badge", None).await).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(value["error"], "not_found");
    assert_eq!(
        value["message"],
        "Accounts are not enabled on this instance."
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn registered_badge_known_and_unknown_user() {
    let test_db = TestDb::new().await;
    let router = common::accounts::app(&ServerConfig::default(), Some(test_db.db().clone()));
    // The badge ignores the username: known and unknown users get the same
    // count-only shields.io redirect.
    for path in [
        "/registered/badge",
        "/registered/badge?user=alice",
        "/registered/badge?user=nobody",
    ] {
        let request = Request::builder()
            .uri(path)
            .body(Body::empty())
            .expect("request builds");
        let response = router
            .clone()
            .oneshot(request)
            .await
            .expect("request succeeds");
        assert_eq!(response.status(), StatusCode::FOUND);
        let location = response
            .headers()
            .get(header::LOCATION)
            .expect("location header")
            .to_str()
            .expect("utf-8");
        assert!(location.starts_with("https://img.shields.io/badge/Registered%20Users-"));
        assert!(location.ends_with("-blue"));
        assert_eq!(
            response
                .headers()
                .get(header::CACHE_CONTROL)
                .map(|v| v.to_str().ok()),
            Some(Some("public, max-age=30"))
        );
    }
    test_db.drop_schema().await;
}

#[tokio::test]
async fn opensearch_suggestions_format() {
    // The OpenSearch JSON format: [query, [suggestions]].
    let (status, value) =
        json_of(send("GET", "/opensearch/suggestions?query=test", None).await).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value, serde_json::json!(["test", ["test-a", "test-b"]]));

    let (status, value) = json_of(send("GET", "/opensearch/suggestions", None).await).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(value["error"], "invalid_request");
    assert_eq!(value["message"], "query is a required parameter");

    let long = "a".repeat(101);
    let (status, value) = json_of(
        send(
            "GET",
            &format!("/opensearch/suggestions?query={long}"),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(value["error"], "invalid_request");
    assert_eq!(value["message"], "query is too long");
}

#[tokio::test]
async fn cors_headers_on_api_routes() {
    // Upstream sends no Access-Control-Allow-* headers anywhere.
    for path in ["/config", "/c/channel", "/registered/badge"] {
        let response = send("GET", path, None).await;
        assert!(
            response
                .headers()
                .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
                .is_none(),
            "no ACAO on {path}"
        );
    }
}

#[tokio::test]
async fn cors_preflight_options() {
    // Upstream answers every OPTIONS request with 200 and an empty body.
    for path in ["/config", "/c/channel", "/anything"] {
        let response = send("OPTIONS", path, None).await;
        assert_eq!(response.status(), StatusCode::OK, "preflight on {path}");
        assert!(
            response
                .headers()
                .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
                .is_none()
        );
        let body = to_bytes(response.into_body(), 4096)
            .await
            .expect("body reads");
        assert!(body.is_empty(), "empty preflight body on {path}");
    }
}

#[tokio::test]
async fn ui_routes_have_no_cors_headers() {
    let response = send("GET", "/ui/login", None).await;
    assert!(
        response.status().is_client_error() || (200..400).contains(&response.status().as_u16())
    );
    assert!(
        response
            .headers()
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .is_none()
    );
}

#[tokio::test]
async fn rss_playlist_is_valid_xml_with_items() {
    let response = send("GET", "/rss/playlists/abc123", None).await;
    assert_eq!(response.status(), StatusCode::OK);
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.to_string());
    let (_status, body) = body_of(response).await;
    assert_eq!(content_type.as_deref(), Some("application/atom+xml"));
    let parsed = roxmltree::Document::parse(&body).expect("the body is XML");
    let root = parsed.root_element();
    assert_eq!(
        root.tag_name().name(),
        "rss",
        "the root is an <rss> element"
    );
    assert!(
        root.descendants()
            .any(|node| node.tag_name().name() == "item"),
        "the feed has items: {body}"
    );
}

#[tokio::test]
async fn rss_playlist_links_use_public_url() {
    let (_status, body) = body_of(send("GET", "/rss/playlists/abc123", None).await).await;
    assert!(
        body.contains("http://127.0.0.1:8080/playlist?list=abc123"),
        "the feed link uses the public base: {body}"
    );
}

#[tokio::test]
async fn rss_playlist_invalid_id_is_error() {
    let response = send("GET", "/rss/playlists/", None).await;
    assert!(
        !response.status().is_success(),
        "an empty playlist id is an error, got {:?}",
        response.status()
    );
}

#[tokio::test]
async fn rss_playlist_not_found_matches_upstream() {
    let (status, value) = json_of(send("GET", "/rss/playlists/notfound", None).await).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(value["error"], "not_found");
}

/// The plain playlist route maps an unknown playlist to a 404, the way a
/// deleted playlist should once the extractor maps YouTube's 400 answer.
#[tokio::test]
async fn playlist_not_found_returns_404() {
    let (status, value) = json_of(send("GET", "/playlists/notfound", None).await).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(value["error"], "not_found");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn config_registration_disabled_follows_settings() {
    let test_db = TestDb::new().await;
    let database = test_db.db().clone();

    // No database: registration stays disabled.
    let (status, value) = common::get_json("/config").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value["registrationDisabled"], true);

    // Database with registration enabled: the flag follows the setting.
    let mut config = ServerConfig::default();
    config.accounts.registration_enabled = true;
    let router = common::accounts::app(&config, Some(database.clone()));
    let (status, value) = common::accounts::get_json(router, "/config", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value["registrationDisabled"], false);

    // Database with the default (registration disabled): disabled again.
    let router = common::accounts::app(&ServerConfig::default(), Some(database));
    let (status, value) = common::accounts::get_json(router, "/config", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value["registrationDisabled"], true);
    test_db.drop_schema().await;
}

/// The proxy runs its own CORS preflight, so the compatibility middleware
/// must not shadow OPTIONS on /proxy paths with an empty 200.
#[tokio::test]
async fn proxy_preflight_keeps_proxy_cors_headers() {
    let response = send(
        "OPTIONS",
        "/proxy/videoplayback?host=rr1---sn-x.googlevideo.com",
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .and_then(|v| v.to_str().ok()),
        Some("*"),
        "the proxy's own CORS headers survive the preflight middleware"
    );
}

/// OPTIONS on API paths is still answered with an empty 200 and no CORS
/// headers, as upstream does.
#[tokio::test]
async fn api_preflight_still_empty_200() {
    let response = send("OPTIONS", "/config", None).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        response
            .headers()
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .is_none(),
        "the API preflight sends no access-control-allow-origin header"
    );
}
