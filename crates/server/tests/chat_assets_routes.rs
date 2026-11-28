//! Route tests for `GET /x/chat/twitch/{login}/assets`: the camelCase
//! shape, server-side proxying of every image URL, invalid logins, partial
//! provider failure and the cache. All provider traffic goes through an
//! injected fake — no network.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use api::AssetBundle;
use api::AssetsFetch;
use api::ChatAssetsCache;
use api::ChatAssetsProvider;
use api::EmoteAsset;
use api::EmoteProvider;
use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use relay::RelayConfig;
use server::app::build_api_state;
use server::server_config::ServerConfig;
use tower::ServiceExt;

/// A fake provider: fixed global and channel parts, counted calls.
struct FakeProvider {
    global_calls: AtomicUsize,
    channel_calls: AtomicUsize,
    /// When false, the channel part stays empty (one provider "failed").
    channel_ready: bool,
}

impl ChatAssetsProvider for FakeProvider {
    fn global(&self) -> AssetsFetch {
        self.global_calls.fetch_add(1, Ordering::SeqCst);
        let mut bundle = AssetBundle::default();
        bundle.badges.insert(
            "admin/1".to_string(),
            "https://static-cdn.jtvnw.net/badges/v1/admin/1/3".to_string(),
        );
        bundle.emotes.insert(
            "gG".to_string(),
            EmoteAsset {
                url: "https://cdn.7tv.app/emote/2023/2x.webp".to_string(),
                provider: EmoteProvider::SevenTv,
                zero_width: false,
            },
        );
        Box::pin(async move { bundle })
    }

    fn channel(&self, login: String) -> AssetsFetch {
        self.channel_calls.fetch_add(1, Ordering::SeqCst);
        let mut bundle = AssetBundle::default();
        if self.channel_ready {
            bundle.badges.insert(
                "moderator/1".to_string(),
                "https://static-cdn.jtvnw.net/badges/v1/moderator/1/3".to_string(),
            );
            bundle.emotes.insert(
                "pepeL".to_string(),
                EmoteAsset {
                    url: format!("https://cdn.frankerfacez.com/emote/{login}/2"),
                    provider: EmoteProvider::Ffz,
                    zero_width: true,
                },
            );
        }
        Box::pin(async move { bundle })
    }
}

fn assets_router(provider: FakeProvider) -> Router {
    let cache = ChatAssetsCache::new(Arc::new(provider) as Arc<dyn ChatAssetsProvider>);
    let state = build_api_state(
        &ServerConfig::default(),
        common::StubExtractor,
        RelayConfig::default(),
        None,
    )
    .with_chat_assets(cache);
    api::router(state)
}

async fn get_json(router: Router, uri: &str) -> serde_json::Value {
    let response = router
        .oneshot(
            Request::builder()
                .uri(uri)
                .body(Body::empty())
                .expect("request builds"),
        )
        .await
        .expect("request succeeds");
    assert_eq!(response.status(), StatusCode::OK, "{uri} answers 200");
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "application/json",
        "the assets answer is JSON"
    );
    assert_eq!(
        response.headers()[header::CACHE_CONTROL],
        "no-store",
        "caching lives server-side, not in nginx"
    );
    let bytes = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        axum::body::to_bytes(response.into_body(), 1 << 20),
    )
    .await
    .expect("body arrives")
    .expect("body reads");
    serde_json::from_slice(&bytes).expect("the body is JSON")
}

#[tokio::test]
async fn assets_are_proxied_and_camel_case() {
    let body = get_json(
        assets_router(FakeProvider {
            global_calls: AtomicUsize::new(0),
            channel_calls: AtomicUsize::new(0),
            channel_ready: true,
        }),
        "/x/chat/twitch/pajlada/assets",
    )
    .await;
    let base = "http://127.0.0.1:8080/proxy";
    let badge = body["badges"]["moderator/1"]
        .as_str()
        .expect("the channel badge is present");
    assert!(
        badge.starts_with(&format!("{base}/badges/v1/moderator/1/3?"))
            && badge.contains("host=static-cdn.jtvnw.net"),
        "badge URL is proxied: {badge}"
    );
    assert!(
        body["badges"]["admin/1"].is_string(),
        "global badges merge in"
    );
    let emote = &body["emotes"]["pepeL"];
    let url = emote["url"].as_str().expect("the emote URL is a string");
    assert!(
        url.starts_with(&format!("{base}/emote/pajlada/2?"))
            && url.contains("host=cdn.frankerfacez.com"),
        "emote URL is proxied: {url}"
    );
    assert_eq!(emote["provider"], "ffz", "provider is lowercase");
    assert_eq!(emote["zeroWidth"], true, "the flag is camelCase");
    assert_eq!(body["emotes"]["gG"]["provider"], "7tv");
}

#[tokio::test]
async fn invalid_login_is_400() {
    let router = assets_router(FakeProvider {
        global_calls: AtomicUsize::new(0),
        channel_calls: AtomicUsize::new(0),
        channel_ready: true,
    });
    for bad in ["Bad%21Login", "%20pajlada", "a%20b"] {
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/x/chat/twitch/{bad}/assets"))
                    .body(Body::empty())
                    .expect("request builds"),
            )
            .await
            .expect("request succeeds");
        assert_eq!(
            response.status(),
            StatusCode::BAD_REQUEST,
            "{bad} is rejected before any provider call"
        );
    }
}

#[tokio::test]
async fn partial_provider_failure_still_answers_200() {
    let body = get_json(
        assets_router(FakeProvider {
            global_calls: AtomicUsize::new(0),
            channel_calls: AtomicUsize::new(0),
            channel_ready: false,
        }),
        "/x/chat/twitch/pajlada/assets",
    )
    .await;
    assert!(
        !body["emotes"].get("pepeL").is_some(),
        "the failed channel provider contributes nothing: {body}"
    );
    assert!(body["emotes"]["gG"].is_object(), "the global part survives");
    assert!(body["badges"]["admin/1"].is_string());
}

#[tokio::test]
async fn cache_hit_does_not_refetch() {
    let provider = Arc::new(FakeProvider {
        global_calls: AtomicUsize::new(0),
        channel_calls: AtomicUsize::new(0),
        channel_ready: true,
    });
    let cache = ChatAssetsCache::new(Arc::clone(&provider) as Arc<dyn ChatAssetsProvider>);
    let state = build_api_state(
        &ServerConfig::default(),
        common::StubExtractor,
        RelayConfig::default(),
        None,
    )
    .with_chat_assets(cache);
    let router = api::router(state);
    let first = get_json(router.clone(), "/x/chat/twitch/pajlada/assets").await;
    let second = get_json(router, "/x/chat/twitch/pajlada/assets").await;
    assert_eq!(first, second);
    assert_eq!(provider.global_calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        provider.channel_calls.load(Ordering::SeqCst),
        1,
        "the second request is served from the cache"
    );
}

#[tokio::test]
async fn no_piped_compatible_path_serves_assets() {
    let router = assets_router(FakeProvider {
        global_calls: AtomicUsize::new(0),
        channel_calls: AtomicUsize::new(0),
        channel_ready: true,
    });
    for uri in [
        "/chat/twitch/pajlada/assets",
        "/api/v1/chat/twitch/pajlada/assets",
    ] {
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(uri)
                    .body(Body::empty())
                    .expect("request builds"),
            )
            .await
            .expect("request succeeds");
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{uri} stays 404");
    }
}
