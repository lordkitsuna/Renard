//! axum JSON handlers for the Piped-compatible public API.
//!
//! One handler module per endpoint family; request and response types
//! come from the `model` crate.

mod account_refusal;
mod accounts;
mod admin;
mod api_error;
mod api_keys;
mod app_feed;
mod app_me;
mod app_notifications;
mod app_progress;
mod app_sessions;
mod app_watch;
mod audio_download;
mod cache_control;
mod channel;
mod chat_assets;
mod chat_hub;
pub mod client_addr;
mod client_slots;
mod clips;
mod comments;
mod config;
mod dash_manifest;
mod dearrow;
mod download_pump;
mod error_code;
mod extensions;
mod feed;
mod feed_rss;
mod feed_stored;
mod feed_token;
mod group_ops;
mod history;
mod hls;
mod inbound_limit;
mod item_flags_recorder;
mod kept_answers;
pub mod login_gate;
mod login_limit;
mod ltsync;
pub mod openapi;
mod piped_compat;
mod player_handoff;
mod playlist;
mod playlist_prefs;
mod playlist_rss;
mod playlists;
mod playlists_public;
mod preferences;
pub mod proxy_images;
mod sabr_index_seed;
mod sabr_manifest;
mod sabr_proxy;
mod sabr_serve;
mod sabr_token_source;
mod sabr_url_signer;
mod search;
mod send_limit;
pub mod session_memo;
mod sponsors;
mod stream_urls;
mod streams;
pub mod sub_formats;
mod subscriptions;
mod subscriptions_io;
mod transcript;
mod trending;
mod twitch_art;
mod twitch_chat_ops;
mod twitch_chat_send;
mod twitch_feed;
mod twitch_hls;
mod twitch_sessions;
mod twitch_vod;
mod video_download;
mod viewer_streams;
mod vod_chat;
mod watch_reports;
mod web_feed;
pub mod web_images;
mod web_session;
mod x_chat;
mod x_chat_twitch;
mod x_feed;
mod x_live;
mod x_sabr_hold;
mod x_twitch;
mod x_twitch_session;
mod x_watch_reports;
mod x_youtube_cookies;
mod youtube_cookie_input;
mod youtube_replay;
mod youtube_session_keep;

pub use crate::admin::{AdminOverview, admin_overview, mark_started, user_is_admin};
pub use crate::api_error::{AGE_RESTRICTED_MESSAGE, ApiError};
pub use crate::api_keys::{NewApiKey, new_api_key};
pub use crate::channel::valid_channel_id;
pub use crate::chat_assets::{
    AssetBundle, AssetsFetch, ChatAssetsCache, ChatAssetsProvider, TwitchChatAssets,
};
pub use crate::chat_hub::{
    ChatConnect, ChatConnector, ChatError, ChatHub, ChatStream, Subscription,
};
pub use crate::client_addr::PeerAddr;
pub use crate::client_slots::ClientCaps;
pub use crate::clips::valid_clip_id;
pub use crate::config::{AccountsSettings, ApiState, ConfigResponse, router};
pub use crate::feed::ChannelFeedCache;
pub use crate::feed::authenticated_feed_items;
pub use crate::feed::channel_meta_of;
pub use crate::feed::items_from_channel;
pub use crate::feed::subscription_ids;
pub use crate::feed_token::{
    FEED_TOKEN_PREFIX, FeedTokenError, NewFeedToken, feed_rss_url, feed_token_created,
    is_feed_token, remove_feed_token, rotate_feed_token,
};
pub use crate::group_ops::{
    GroupOpError, GroupView, MAX_GROUPS_PER_USER, create_user_group, delete_user_group,
    rename_user_group, set_user_group_channels, user_group, user_groups,
};
pub use crate::inbound_limit::{InboundLimits, LimitsConfig};
pub use crate::item_flags_recorder::ItemFlagsRecorder;
pub use crate::login_limit::LoginLimiter;
pub use crate::piped_compat::preflight;
pub use crate::playlists::{
    PlaylistOpError, public_user_playlist, user_owns_playlist, user_playlist_add_video,
    user_playlist_create, user_playlist_delete, user_playlist_edit, user_playlist_list,
    user_playlist_remove_video,
};
pub use crate::preferences::{
    BUFFER_SECONDS, Codec, Collapse, FeedView, PrefsError, QUALITIES, Theme, UiPrefs, load_prefs,
    update_prefs,
};
pub use crate::sabr_manifest::build_sabr_mpd;
pub use crate::sabr_proxy::SABR_URL_TTL_SECS;
pub use crate::sabr_proxy::signed_sabr_url;
pub use crate::sabr_proxy::verify_signed;
pub use crate::sabr_serve::{
    SabrOpen, SabrSegmentSource, SabrServe, SabrServeError, sabr_input_from_streams,
    sabr_input_with_version,
};
pub use crate::send_limit::{SEND_LIMIT, SendLimiter};
pub use crate::subscriptions::{
    SubscriptionRow, is_subscribed, list_user_subscriptions, subscribe_user, unsubscribe_user,
};
pub use crate::subscriptions_io::export_parts;
pub use crate::transcript::{
    Transcript, TranscriptCue, TranscriptError, TranscriptTrack, video_transcript,
};
pub use crate::twitch_chat_ops::{
    TwitchLinkPoll, TwitchLinkStarted, TwitchOpError, twitch_chat_send_enabled, twitch_link_poll,
    twitch_link_start, twitch_linked_account, twitch_send_chat, twitch_unlink_account,
};
pub use crate::twitch_chat_send::TwitchChatSender;
pub use crate::twitch_feed::{twitch_feed_items, twitch_stream_item};
pub use crate::twitch_sessions::{
    TwitchSessionError, TwitchSessions, normalize_twitch_token, remove_twitch_session,
    store_twitch_session, twitch_session_status,
};
pub use crate::viewer_streams::{
    SignedInAttempt, ViewerStreams, viewer_streams, watch_page_streams,
};
pub use crate::vod_chat::{TwitchVodChat, VodChatCache, VodChatFetch, VodChatSource};
pub use crate::web_feed::{feed_seen_at, touch_feed_seen, watched_video_ids};
pub use crate::web_session::{
    ResolvedWebSession, WebSession, WebSessionRejection, cookie_token, parse_form,
    parse_form_values, request_origin_ok, rescope_session_cookie, sanitize_next, security_headers,
    verify_csrf,
};
pub use crate::x_chat_twitch::{
    ChatSendFuture, DeviceStart, LinkStartError, LinkStatus, SendOutcome, TwitchAccountView,
    TwitchChatSend, TwitchLinkStore,
};
pub use crate::x_live::notify_live_changed;
pub use crate::x_twitch::{TwitchImportResponse, import_twitch_follows};
pub use crate::x_youtube_cookies::{
    CookieOpError, TEST_INTERVAL as YOUTUBE_COOKIE_TEST_INTERVAL, YouTubeCookies,
    kept_viewer_credentials, remove_youtube_cookie, store_youtube_cookie, test_youtube_cookie,
    viewer_credentials, youtube_cookie_status,
};
pub use crate::youtube_cookie_input::{MAX_COOKIE_INPUT_BYTES, normalize_cookie_input};
pub use crate::youtube_session_keep::{KEEP_INTERVAL, spawn_session_keep};
pub use db::twitch_live_for_user;
pub use db::{
    ApiKey, HistoryRow, Playlist as UserPlaylist, PlaylistVideo as UserPlaylistVideo,
    PublicPlaylist as PublicUserPlaylist, TwitchLiveRow, TwitchSession, YouTubeAccount,
    YouTubeCookieTest, YoutubeLiveRow,
};
pub use model::search::ContentItem;
pub use model::source::{ChannelMeta, ChannelRef, LiveStatus, Service};
pub use model::streams::{ItemAccess, StreamItem};
pub use model::video_id::VideoId;
pub use sources::TwitchOAuthClient;
pub use sources::TwitchSource;
pub use sources::{ChannelMetaSource, Source, VodInfoSource, VodItem, VodListSource};
// The asset types cross the crate boundary in `AssetBundle` and the
// provider trait, so they are part of the api surface.
pub use sources::{EmoteAsset, EmoteMap, EmoteProvider};
pub use sources::{SESSION_REJECTED, SourceError};
pub use sources::{TwitchChannelHit, TwitchSearch, TwitchStreamHit};
pub use sources::{VodChatComment, VodChatPage};

mod web_history;
mod web_playlist_prefs;
pub use web_history::record_web_watch;
pub use web_playlist_prefs::{playlist_remember, set_playlist_remember};
