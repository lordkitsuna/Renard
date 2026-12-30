//! The public API state, router and the GET /config response.

use std::sync::Arc;

use axum::Router;
use axum::extract::State;
use axum::middleware;
use axum::response::Json;
use axum::routing::delete;
use axum::routing::get;
use axum::routing::patch;
use axum::routing::post;
use axum::routing::put;

use extractor::Extractor;
use relay::DeArrowClient;
use relay::RydClient;
use relay::SponsorBlockClient;

use crate::accounts::{delete_user, login, logout, register};
use crate::api_keys::{x_create_api_key, x_list_api_keys, x_revoke_api_key};
use crate::cache_control::cache_control;
use crate::channel::{channel, channel_next, channel_tab, user, user_handle};
use crate::chat_assets::ChatAssetsCache;
use crate::chat_hub::ChatHub;
use crate::comments::{comments, comments_next};
use crate::dash_manifest::dash_manifest;
use crate::dearrow::dearrow;
use crate::error_code::add_error_code;
use crate::feed::{ChannelFeedCache, feed, feed_rss, unauthenticated, unauthenticated_rss};
use crate::history::{
    clear_history, delete_watch, get_history_settings, list_history, record_watch,
    set_history_settings,
};
use crate::hls::{hls_master, hls_media};
use crate::inbound_limit::{InboundLimits, limit};
use crate::ltsync::{
    ltsync_add_group_channel, ltsync_add_playlist_videos, ltsync_clear_watch_history,
    ltsync_create_group, ltsync_create_playlist, ltsync_delete, ltsync_delete_group,
    ltsync_delete_playlist, ltsync_delete_playlist_bookmark, ltsync_delete_watch_history,
    ltsync_get_group, ltsync_get_playlist, ltsync_get_playlist_bookmark, ltsync_get_subscription,
    ltsync_get_watch_history, ltsync_list_groups, ltsync_list_playlist_bookmarks,
    ltsync_list_playlists, ltsync_list_subscriptions, ltsync_list_watch_history, ltsync_login,
    ltsync_meta, ltsync_patch_watch_history, ltsync_put_watch_history, ltsync_register,
    ltsync_remove_group_channel, ltsync_remove_playlist_video, ltsync_rename_group,
    ltsync_rename_subscription, ltsync_subscribe, ltsync_unsubscribe, ltsync_update_playlist,
    ltsync_upsert_playlist_bookmark, ltsync_upsert_subscription,
};
use crate::piped_compat::opensearch_suggestions;
use crate::piped_compat::registered_badge;
use crate::playlist::{playlist, playlist_next};
use crate::playlist_prefs::{delete_playlist_pref, list_playlist_prefs, set_playlist_pref};
use crate::playlist_rss::playlist_rss;
use crate::playlists::{
    add_videos, clear_playlist, create_playlist, delete_playlist, import_playlist, remove_video,
    rename_playlist, set_description, user_playlists,
};
use crate::search::{search, search_next, suggestions};
use crate::sponsors::sponsors;
use crate::streams::streams;
use crate::subscriptions::{
    import, subscribe, subscribed, subscriptions, unauthenticated_get, unauthenticated_post,
    unsubscribe,
};
use crate::subscriptions_io::{export_subscriptions, import_subscriptions};
use crate::trending::trending;
use crate::twitch_hls::{twitch_master, twitch_variant};
use crate::twitch_vod::{twitch_vod_info, twitch_vod_list, twitch_vod_master, twitch_vod_variant};
use crate::vod_chat::twitch_vod_chat;
use crate::web_session::ui_router;
use crate::x_chat::twitch_chat_assets;
use crate::x_chat::twitch_chat_sse;
use crate::x_chat::youtube_chat_sse;
use crate::x_feed::{x_feed, x_streams, x_subscriptions};
use crate::x_live::x_live;
use crate::x_twitch::{x_delete_subscription, x_import_twitch};

/// The state of the public API, generic over the [`Extractor`] it hands out.
pub struct ApiState<E> {
    /// The extractor that fetches stream metadata.
    pub extractor: Arc<E>,
    /// The base of the proxy URLs handed out in API responses.
    pub public_url_proxy_base: String,
    /// The public base URL the server is reached at (no trailing slash).
    pub public_url: String,
    /// When set, proxied URLs carry a matching `qhash`.
    pub hash_secret: Option<String>,
    /// The SponsorBlock relay client.
    pub sponsorblock: Arc<SponsorBlockClient>,
    /// The DeArrow relay client.
    pub dearrow: Arc<DeArrowClient>,
    /// The Return YouTube Dislike relay client.
    pub ryd: Arc<RydClient>,
    /// The maximum video ids per /dearrow request.
    pub max_dearrow_ids: usize,
    /// The inbound per-client rate limits.
    pub limits: InboundLimits,
    /// The failed-login counter shared by all account requests.
    pub login_limiter: Arc<crate::login_limit::LoginLimiter>,
    /// The account database; `None` when accounts are disabled.
    pub db: Option<db::Db>,
    /// The account settings.
    pub accounts: AccountsSettings,
    /// The per-channel upload cache of the feed routes.
    pub feed_cache: ChannelFeedCache,
    /// The Twitch source, used by the follow-import routes.
    pub twitch: Arc<sources::TwitchSource>,
    /// The chat relay hub: one shared upstream chat connection per channel.
    pub chat_hub: ChatHub,
    /// The YouTube live-chat hub: one shared poller per live video.
    pub youtube_chat_hub: ChatHub,
    /// Stored Twitch session tokens for ad-free viewing (off without a key).
    pub twitch_sessions: crate::twitch_sessions::TwitchSessions,
    /// The per-channel cache of chat assets (badges + third-party emotes).
    pub chat_assets: ChatAssetsCache,
    /// The VOD chat source seam (`/x/chat/twitch/vod/{id}`).
    pub vod_chat: Arc<dyn crate::vod_chat::VodChatSource>,
    /// The page cache behind the VOD chat replay route.
    pub vod_chat_cache: crate::vod_chat::VodChatCache,
    /// The Twitch chat-send seam; `None` when no token key is configured,
    /// which disables account linking and sending.
    pub twitch_send: Option<Arc<dyn crate::x_chat_twitch::TwitchChatSend>>,
    /// The pending device-code links, in memory and short-lived.
    pub twitch_links: crate::x_chat_twitch::TwitchLinkStore,
    /// The per-user chat-send rate limiter.
    pub send_limiter: Arc<crate::send_limit::SendLimiter>,
    /// The per-client caps on downloads and chat streams.
    pub client_caps: crate::client_slots::ClientCaps,
    /// The SABR stream table and sid registry behind the SABR-backed
    /// DASH manifest and the `/proxy/sabr/...` routes.
    pub sabr: Arc<crate::sabr_serve::SabrServe>,
    /// The users' own YouTube cookies (yt-auth-3): the sealing key and the
    /// per-user test clock; disabled without a key.
    pub youtube_cookies: crate::x_youtube_cookies::YouTubeCookies,
}

impl<E> Clone for ApiState<E> {
    fn clone(&self) -> Self {
        Self {
            extractor: Arc::clone(&self.extractor),
            public_url_proxy_base: self.public_url_proxy_base.clone(),
            public_url: self.public_url.clone(),
            hash_secret: self.hash_secret.clone(),
            sponsorblock: Arc::clone(&self.sponsorblock),
            dearrow: Arc::clone(&self.dearrow),
            ryd: Arc::clone(&self.ryd),
            max_dearrow_ids: self.max_dearrow_ids,
            limits: self.limits.clone(),
            login_limiter: Arc::clone(&self.login_limiter),
            db: self.db.clone(),
            accounts: self.accounts.clone(),
            feed_cache: self.feed_cache.clone(),
            twitch: Arc::clone(&self.twitch),
            chat_hub: self.chat_hub.clone(),
            youtube_chat_hub: self.youtube_chat_hub.clone(),
            twitch_sessions: self.twitch_sessions.clone(),
            chat_assets: self.chat_assets.clone(),
            vod_chat: Arc::clone(&self.vod_chat),
            vod_chat_cache: self.vod_chat_cache.clone(),
            twitch_send: self.twitch_send.clone(),
            twitch_links: self.twitch_links.clone(),
            send_limiter: Arc::clone(&self.send_limiter),
            client_caps: self.client_caps.clone(),
            sabr: Arc::clone(&self.sabr),
            youtube_cookies: self.youtube_cookies.clone(),
        }
    }
}

/// The account settings of the running server.
#[derive(Clone, Debug, PartialEq)]
pub struct AccountsSettings {
    /// Whether new accounts can be registered.
    pub registration_enabled: bool,
    /// The lifetime of login sessions, in seconds.
    pub session_ttl_secs: i64,
}

const SECONDS_PER_DAY: i64 = 86_400;

impl Default for AccountsSettings {
    fn default() -> Self {
        Self {
            registration_enabled: false,
            session_ttl_secs: 90 * SECONDS_PER_DAY,
        }
    }
}

impl<E> ApiState<E> {
    /// Attaches the account database.
    #[must_use]
    pub fn with_db(mut self, db: Option<db::Db>) -> Self {
        self.db = db;
        self
    }

    /// Replaces the account settings.
    #[must_use]
    pub fn with_accounts(mut self, accounts: AccountsSettings) -> Self {
        self.accounts = accounts;
        self
    }

    /// Replaces the Twitch session-token settings (tests turn them on).
    #[must_use]
    pub fn with_twitch_sessions(
        mut self,
        twitch_sessions: crate::twitch_sessions::TwitchSessions,
    ) -> Self {
        self.twitch_sessions = twitch_sessions;
        self
    }

    /// Replaces the YouTube chat hub (tests inject a fake connector).
    #[must_use]
    pub fn with_youtube_chat_hub(mut self, chat_hub: ChatHub) -> Self {
        self.youtube_chat_hub = chat_hub;
        self
    }

    /// Replaces the Twitch chat hub (tests inject a fake connector).
    #[must_use]
    pub fn with_chat_hub(mut self, chat_hub: ChatHub) -> Self {
        self.chat_hub = chat_hub;
        self
    }

    /// Replaces the VOD chat source (tests inject a fake, like the chat
    /// hub's connector).
    #[must_use]
    pub fn with_vod_chat(mut self, vod_chat: Arc<dyn crate::vod_chat::VodChatSource>) -> Self {
        self.vod_chat = vod_chat;
        self
    }

    /// Replaces the chat assets cache (tests inject a cache over a fake
    /// provider).
    #[must_use]
    pub fn with_chat_assets(mut self, chat_assets: ChatAssetsCache) -> Self {
        self.chat_assets = chat_assets;
        self
    }

    /// Attaches the Twitch chat sender; its absence disables linking and
    /// sending (`None` from the server when no token key is configured).
    #[must_use]
    pub fn with_twitch_send(
        mut self,
        twitch_send: Option<Arc<dyn crate::x_chat_twitch::TwitchChatSend>>,
    ) -> Self {
        self.twitch_send = twitch_send;
        self
    }
}

/// The GET /config response.
///
/// The field set of Piped's `configResponse` (Constants.java:189-198): the
/// `frontend.*` properties (`statusPageUrl`, `donationUrl`) plus
/// `imageProxyUrl`, `countries`, `s3Enabled` and `registrationDisabled`.
/// `extensions` is our additive extension list (never renamed or retyped).
#[derive(Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigResponse {
    donation_url: Option<String>,
    status_page_url: Option<String>,
    image_proxy_url: String,
    s3_enabled: bool,
    registration_disabled: bool,
    countries: Option<Vec<String>>,
    extensions: Vec<String>,
}

impl ConfigResponse {
    /// The response of this deployment: `imageProxyUrl` points at the local
    /// proxy, the unsupported URL fields are null and every boolean is false
    /// except `registrationDisabled`, which follows the running settings.
    pub fn new(image_proxy_url: String, registration_disabled: bool) -> Self {
        Self {
            donation_url: None,
            status_page_url: None,
            image_proxy_url,
            s3_enabled: false,
            registration_disabled,
            countries: None,
            extensions: vec![],
        }
    }

    /// Attaches the extension names; they stay last in the JSON key order.
    #[must_use]
    pub fn with_extensions(mut self, extensions: Vec<&'static str>) -> Self {
        self.extensions = extensions
            .into_iter()
            .map(str::to_string)
            .collect::<Vec<String>>();
        self
    }
}

/// The GET /config handler.
async fn config<E>(State(state): State<ApiState<E>>) -> Json<ConfigResponse>
where
    E: Extractor + Send + Sync + 'static,
{
    let registration_disabled = !(state.db.is_some() && state.accounts.registration_enabled);
    Json(
        ConfigResponse::new(state.public_url_proxy_base.clone(), registration_disabled)
            .with_extensions(crate::extensions::extensions(&state)),
    )
}

/// The axum router of the public API.
pub fn router<E>(state: ApiState<E>) -> Router
where
    E: Extractor + Send + Sync + 'static,
{
    let limits = state.limits.clone();
    Router::new()
        .route("/config", get(config))
        .route("/meta", get(ltsync_meta))
        .route("/streams/{videoId}", get(streams))
        .route("/clips/{clipId}", get(crate::clips::clips::<E>))
        .route("/search", get(search))
        .route("/nextpage/search", get(search_next))
        .route("/suggestions", get(suggestions))
        .route("/channel/{id}", get(channel))
        .route("/user/{name}", get(user))
        .route("/c/{name}", get(user))
        .route("/registered/badge", get(registered_badge))
        .route("/opensearch/suggestions", get(opensearch_suggestions))
        .route("/@/{handle}", get(user_handle))
        .route("/nextpage/channel/{id}", get(channel_next))
        .route("/channels/tabs", get(channel_tab))
        .route("/playlists/{id}", get(playlist))
        .route("/nextpage/playlists/{id}", get(playlist_next))
        .route("/rss/playlists/{id}", get(playlist_rss))
        .route("/comments/{videoId}", get(comments))
        .route("/nextpage/comments/{videoId}", get(comments_next))
        .route("/trending", get(trending))
        .route("/sponsors/{videoId}", get(sponsors))
        .route("/dearrow", get(dearrow))
        .route("/register", post(register))
        .route("/login", post(login))
        .route("/logout", post(logout))
        .route("/user/delete", post(delete_user))
        .route("/subscribe", post(subscribe))
        .route("/unsubscribe", post(unsubscribe))
        .route("/subscribed", get(subscribed))
        .route("/subscriptions", get(subscriptions))
        .route("/v1/account/register", post(ltsync_register))
        .route("/v1/account/register/", post(ltsync_register))
        .route("/v1/account/login", post(ltsync_login))
        .route("/v1/account/login/", post(ltsync_login))
        .route("/v1/account/delete", delete(ltsync_delete))
        .route("/v1/account/delete/", delete(ltsync_delete))
        .route(
            "/v1/subscriptions",
            get(ltsync_list_subscriptions)
                .post(ltsync_subscribe)
                .put(ltsync_upsert_subscription),
        )
        .route(
            "/v1/subscriptions/",
            get(ltsync_list_subscriptions)
                .post(ltsync_subscribe)
                .put(ltsync_upsert_subscription),
        )
        .route(
            "/v1/subscriptions/{channelId}",
            get(ltsync_get_subscription)
                .put(ltsync_rename_subscription)
                .delete(ltsync_unsubscribe),
        )
        .route(
            "/v1/subscriptions/{channelId}/",
            get(ltsync_get_subscription)
                .put(ltsync_rename_subscription)
                .delete(ltsync_unsubscribe),
        )
        .route(
            "/v1/subscriptions/groups",
            post(ltsync_create_group).get(ltsync_list_groups),
        )
        .route(
            "/v1/subscriptions/groups/",
            post(ltsync_create_group).get(ltsync_list_groups),
        )
        .route(
            "/v1/subscriptions/groups/{gid}",
            get(ltsync_get_group)
                .patch(ltsync_rename_group)
                .delete(ltsync_delete_group),
        )
        .route(
            "/v1/subscriptions/groups/{gid}/",
            get(ltsync_get_group)
                .patch(ltsync_rename_group)
                .delete(ltsync_delete_group),
        )
        .route(
            "/v1/subscriptions/groups/{gid}/channels/{channel_id}",
            put(ltsync_add_group_channel).delete(ltsync_remove_group_channel),
        )
        .route(
            "/v1/subscriptions/groups/{gid}/channels/{channel_id}/",
            put(ltsync_add_group_channel).delete(ltsync_remove_group_channel),
        )
        .route(
            "/v1/playlists",
            get(ltsync_list_playlists).post(ltsync_create_playlist),
        )
        .route(
            "/v1/playlists/",
            get(ltsync_list_playlists).post(ltsync_create_playlist),
        )
        .route(
            "/v1/playlists/{playlistId}",
            get(ltsync_get_playlist)
                .patch(ltsync_update_playlist)
                .delete(ltsync_delete_playlist),
        )
        .route(
            "/v1/playlists/{playlistId}/",
            get(ltsync_get_playlist)
                .patch(ltsync_update_playlist)
                .delete(ltsync_delete_playlist),
        )
        .route(
            "/v1/playlists/{playlistId}/videos",
            post(ltsync_add_playlist_videos),
        )
        .route(
            "/v1/playlists/{playlistId}/videos/",
            post(ltsync_add_playlist_videos),
        )
        .route(
            "/v1/playlists/{playlistId}/videos/{videoId}",
            delete(ltsync_remove_playlist_video),
        )
        .route(
            "/v1/playlists/{playlistId}/videos/{videoId}/",
            delete(ltsync_remove_playlist_video),
        )
        .route(
            "/v1/watch_history",
            get(ltsync_list_watch_history)
                .put(ltsync_put_watch_history)
                .delete(ltsync_clear_watch_history),
        )
        .route(
            "/v1/watch_history/",
            get(ltsync_list_watch_history)
                .put(ltsync_put_watch_history)
                .delete(ltsync_clear_watch_history),
        )
        .route(
            "/v1/watch_history/{videoId}",
            get(ltsync_get_watch_history)
                .patch(ltsync_patch_watch_history)
                .delete(ltsync_delete_watch_history),
        )
        .route(
            "/v1/watch_history/{videoId}/",
            get(ltsync_get_watch_history)
                .patch(ltsync_patch_watch_history)
                .delete(ltsync_delete_watch_history),
        )
        .route(
            "/v1/playlist_bookmarks",
            get(ltsync_list_playlist_bookmarks).post(ltsync_upsert_playlist_bookmark),
        )
        .route(
            "/v1/playlist_bookmarks/",
            get(ltsync_list_playlist_bookmarks).post(ltsync_upsert_playlist_bookmark),
        )
        .route(
            "/v1/playlist_bookmarks/{publicPlaylistId}",
            get(ltsync_get_playlist_bookmark).delete(ltsync_delete_playlist_bookmark),
        )
        .route(
            "/v1/playlist_bookmarks/{publicPlaylistId}/",
            get(ltsync_get_playlist_bookmark).delete(ltsync_delete_playlist_bookmark),
        )
        .route("/import", post(import))
        .route("/import/playlist", post(import_playlist))
        .route("/user/playlists", get(user_playlists))
        .route("/user/playlists/create", post(create_playlist))
        .route("/user/playlists/rename", post(rename_playlist))
        .route("/user/playlists/delete", post(delete_playlist))
        .route("/user/playlists/description", patch(set_description))
        .route("/user/playlists/add", post(add_videos))
        .route("/user/playlists/remove", post(remove_video))
        .route("/user/playlists/clear", post(clear_playlist))
        .route(
            "/x/history",
            get(list_history).post(record_watch).delete(clear_history),
        )
        .route(
            "/x/history/settings",
            get(get_history_settings).put(set_history_settings),
        )
        .route(
            "/x/history/{videoId}",
            get(crate::history::get_watch_entry).delete(delete_watch),
        )
        .route("/x/playlist-prefs", get(list_playlist_prefs))
        .route(
            "/x/playlist-prefs/{playlistId}",
            put(set_playlist_pref).delete(delete_playlist_pref),
        )
        .route("/x/dash/{video_id}", get(dash_manifest))
        // SABR segment serving (yt-sabr-3b): signed, sid-bound init and
        // media segments. The static `init` arm is matched by the segment
        // handler too (same path shape), which forwards it.
        .route(
            "/proxy/sabr/{sid}/{format}/init",
            get(crate::sabr_proxy::sabr_init).head(crate::sabr_proxy::sabr_init),
        )
        .route(
            "/proxy/sabr/{sid}/{format}/{segment}",
            get(crate::sabr_proxy::sabr_segment).head(crate::sabr_proxy::sabr_segment),
        )
        .route("/x/hls/{video_id}", get(hls_master))
        .route("/x/hls/{video_id}/{itag}", get(hls_media))
        .route("/x/hls/twitch/{login}", get(twitch_master))
        .route("/x/hls/twitch/{login}/{name}", get(twitch_variant))
        .route("/x/streams/twitch/vod/{vod_id}", get(twitch_vod_info))
        .route("/x/hls/twitch/vod/{vod_id}", get(twitch_vod_master))
        .route("/x/hls/twitch/vod/{vod_id}/{name}", get(twitch_vod_variant))
        .route("/x/channels/twitch/{login}/videos", get(twitch_vod_list))
        .route("/x/import/subscriptions", post(import_subscriptions))
        .route("/x/export/subscriptions", get(export_subscriptions))
        .route("/x/feed", get(x_feed))
        .route("/x/openapi.json", get(crate::openapi::openapi_json))
        .route("/x/feed/items", get(crate::x_feed::x_feed_items))
        .route("/x/streams/{service}/{video_id}", get(x_streams))
        .route("/x/live", get(x_live))
        .route("/x/chat/twitch/{login}", get(twitch_chat_sse))
        .route("/x/chat/youtube/{videoId}", get(youtube_chat_sse))
        .route(
            "/x/chat/youtube/replay/{videoId}",
            get(crate::youtube_replay::youtube_replay),
        )
        .route(
            "/x/transcript/{videoId}",
            get(crate::transcript::transcript_route),
        )
        .route("/x/app/v1/feed", get(crate::app_feed::app_feed))
        .route("/x/app/v1/me", get(crate::app_me::app_me))
        .merge(crate::app_sessions::session_routes::<E>())
        .route(
            "/x/app/v1/notifications",
            get(crate::app_notifications::news),
        )
        .route(
            "/x/app/v1/notifications/channels",
            get(crate::app_notifications::channels).put(crate::app_notifications::set_channels),
        )
        .route(
            "/x/app/v1/progress",
            post(crate::app_progress::app_progress),
        )
        .route(
            "/x/app/v1/progress/twitch/{vodId}",
            get(crate::app_progress::vod_progress),
        )
        .route(
            "/x/app/v1/watch/{videoId}",
            get(crate::app_watch::app_watch),
        )
        .route("/x/admin/overview", get(crate::admin::admin_overview_route))
        .route(
            "/x/preferences",
            get(crate::preferences::x_get_preferences)
                .patch(crate::preferences::x_patch_preferences),
        )
        .route(
            "/x/download/{videoId}/audio",
            get(crate::audio_download::audio_download),
        )
        .route(
            "/x/download/{videoId}/formats",
            get(crate::video_download::download_formats),
        )
        .route(
            "/x/download/{videoId}/video",
            get(crate::video_download::video_download),
        )
        .route("/x/chat/twitch/{login}/assets", get(twitch_chat_assets))
        .route("/x/chat/twitch/vod/{id}", get(twitch_vod_chat))
        .merge(crate::x_chat_twitch::twitch_chat_send_routes::<E>())
        .merge(crate::x_youtube_cookies::youtube_cookie_routes::<E>())
        .merge(crate::x_watch_reports::watch_report_routes::<E>())
        .merge(crate::x_sabr_hold::sabr_hold_routes::<E>())
        .merge(crate::x_twitch_session::twitch_session_routes::<E>())
        .merge(crate::feed_token::feed_token_routes::<E>())
        .route("/x/subscriptions", get(x_subscriptions))
        .route("/x/import/twitch", post(x_import_twitch))
        .route(
            "/x/subscriptions/{service}/{id}",
            delete(x_delete_subscription),
        )
        .route("/x/api-keys", get(x_list_api_keys).post(x_create_api_key))
        .route("/x/api-keys/{id}", delete(x_revoke_api_key))
        .route(
            "/subscriptions/unauthenticated",
            get(unauthenticated_get).post(unauthenticated_post),
        )
        .route("/feed", get(feed))
        .route("/feed/rss", get(feed_rss))
        .route(
            "/feed/unauthenticated",
            get(unauthenticated).post(unauthenticated),
        )
        .route("/feed/unauthenticated/rss", get(unauthenticated_rss))
        // The web-UI routes of phase 5a; their own security-header layer
        // lives inside `ui_router`, merged in before the shared layers.
        .merge(ui_router())
        .layer(middleware::from_fn(cache_control))
        .layer(middleware::from_fn_with_state(limits, limit))
        // Outside the limiter, so that its 429 carries a code as well.
        .layer(middleware::from_fn(add_error_code))
        .with_state(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn json_fields_match_piped() {
        let response = ConfigResponse::new("https://ex.com/proxy".to_string(), true);
        let value: serde_json::Value = serde_json::to_value(&response).expect("serializes");
        let object = value.as_object().expect("the response is a JSON object");
        let keys = object.keys().cloned().collect::<BTreeSet<_>>();
        // The 5j-1 step added `extensions` after the Piped fields.
        let expected = [
            "countries",
            "donationUrl",
            "extensions",
            "imageProxyUrl",
            "registrationDisabled",
            "s3Enabled",
            "statusPageUrl",
        ];
        assert_eq!(
            keys,
            expected
                .map(String::from)
                .into_iter()
                .collect::<BTreeSet<_>>(),
            "the JSON key set equals Piped's /config field set"
        );
        assert_eq!(
            object.get("imageProxyUrl"),
            Some(&serde_json::Value::String(
                "https://ex.com/proxy".to_string()
            )),
            "imageProxyUrl is the given base"
        );
        assert_eq!(
            object.get("registrationDisabled"),
            Some(&serde_json::Value::Bool(true)),
            "registration is disabled until phase 4"
        );
    }
}
