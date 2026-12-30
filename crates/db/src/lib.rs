//! PostgreSQL access: sqlx pool, embedded migrations, queries.
//!
//! Runtime queries only: `sqlx::query_as::<_, T>()` + `FromRow`, never the
//! `query!` macros. Migrations are embedded with `sqlx::migrate!`.

mod api_keys;
mod bookmarks;
mod db;
mod error;
mod feed_store;
mod feed_tokens;
mod groups;
mod history;
mod history_v1;
mod metadata_cache;
mod notifications;
mod playlist_prefs;
mod playlists;
mod playlists_v1;
mod sessions;
mod subscriptions;
mod testing;
mod token_crypto;
mod twitch_accounts;

mod channel_meta;
mod instance_counts;
mod item_flags;
mod twitch_live;
mod twitch_sessions;
mod twitch_vods;
mod user_preferences;
mod users;
mod x_feed;
mod youtube_accounts;
mod youtube_live;

pub use api_keys::ApiKey;
pub use bookmarks::Bookmark;
pub use db::Db;
pub use error::DbError;
pub use feed_store::{
    CLAIM_LEASE_SECS, DueChannel, FEED_INTERVAL_GONE_SECS, FEED_INTERVAL_INITIAL_SECS,
    FEED_INTERVAL_MAX_SECS, FEED_INTERVAL_MIN_SECS, FeedItemRow, GONE_THRESHOLD, StoredFeedItem,
    next_interval_secs, recently_refreshed_channel_ids,
};
pub use groups::SubscriptionGroup;
pub use history::{HistoryRow, clamp_position};
pub use history_v1::WatchV1;
pub use metadata_cache::CachedMetadata;
pub use notifications::{ChannelNotifications, News};
pub use playlist_prefs::PlaylistPref;
pub use playlists::{
    MAX_USER_PLAYLISTS, Playlist, PlaylistVideo, PlaylistVideoInput, PublicPlaylist,
};
pub use playlists_v1::{V1Playlist, V1Video};
pub use sessions::Session;
pub use subscriptions::Subscription;
pub use testing::TestDb;

pub use channel_meta::ChannelMetaRow;
pub use instance_counts::InstanceCounts;
pub use item_flags::ItemFlags;
pub use token_crypto::CryptoError;
pub use token_crypto::HASH_SECRET_DOMAIN;
pub use token_crypto::TOKEN_KEY_DOMAIN;
pub use token_crypto::TokenKey;
pub use token_crypto::{
    TWITCH_SESSION_HASH_SECRET_DOMAIN, TWITCH_SESSION_KEY_DOMAIN,
    YOUTUBE_COOKIE_HASH_SECRET_DOMAIN, YOUTUBE_COOKIE_KEY_DOMAIN,
};
pub use token_crypto::{decrypt, decrypt_bound, encrypt, encrypt_bound};
pub use twitch_accounts::TwitchAccount;
pub use twitch_accounts::TwitchAccountInput;
pub use twitch_accounts::TwitchCredential;
pub use twitch_live::{
    PendingVod, TwitchFollow, TwitchLiveRow, TwitchLiveStatus, twitch_apply_round,
    twitch_follow_channels, twitch_live_flags, twitch_live_for_user,
};
pub use twitch_sessions::{TwitchSession, TwitchSessionToken};
pub use twitch_vods::{TwitchVodRow, VOD_ROWS_PER_CHANNEL, vod_item_id};
pub use users::User;
pub use x_feed::{FeedBefore, NewestFeedQuery, XFeedCursor, XFeedItem, XSubscription};
pub use youtube_accounts::{YouTubeAccount, YouTubeCookie, YouTubeCookieTest};
pub use youtube_live::{YoutubeLiveItem, YoutubeLiveRow};

#[cfg(test)]
#[path = "migrations_tests.rs"]
mod tests;
