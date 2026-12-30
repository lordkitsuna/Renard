//! Server-rendered frontend: maud pages + embedded static assets.
//!
//! 5b adds the layout shell, the sign-in and home pages, the embedded
//! stylesheet, and the source-agnostic item card.

mod admin;
mod api_keys;
mod assets;
mod brand;
mod card;
mod channel;
mod channel_tabs;

#[cfg(test)]
#[path = "channel_tabs_tests.rs"]
mod channel_tabs_tests;
mod comments;
mod feed;
mod feed_filter;
mod feed_group;
mod feed_link;
mod format;
mod layout;
mod pages;
mod playlist;
mod playlist_prefs;
mod playlist_queue;

#[cfg(test)]
#[path = "playlist_queue_tests.rs"]
mod playlist_queue_tests;
mod preferences;
mod prefetch;
mod rich_text;
mod search;
mod search_twitch;
mod sub_groups;
mod subscriptions;
mod subscriptions_io;
mod transcript;
mod twitch;
mod twitch_adfree;
mod twitch_link;
mod twitch_public;

#[cfg(test)]
#[path = "twitch_public_tests.rs"]
mod twitch_public_tests;
mod urlenc;
mod user_playlists;
mod watch;
mod watch_next;
mod youtube_cookies;
mod youtube_urls;

pub use assets::{
    css_hash, htmx_hash, player_hash, player_history_hash, player_mini_hash, player_sb_hash,
    shaka_hash, static_css, static_htmx, static_player, static_player_history, static_player_mini,
    static_player_sb, static_shaka, static_ui, ui_hash,
};
pub use card::{
    CardItem, ChannelCard, ItemKind, PlaylistCard, channel_card, item_card, playlist_card,
    safe_href, stream_kind,
};
pub use layout::{SessionView, layout};
pub use pages::router;

#[cfg(test)]
#[path = "api_keys_tests.rs"]
mod api_keys_tests;

#[cfg(test)]
#[path = "assets_tests.rs"]
mod assets_tests;

#[cfg(test)]
#[path = "brand_tests.rs"]
mod brand_tests;

#[cfg(test)]
#[path = "card_tests.rs"]
mod card_tests;

#[cfg(test)]
#[path = "feed_filter_tests.rs"]
mod feed_filter_tests;

#[cfg(test)]
#[path = "feed_tests.rs"]
mod feed_tests;

#[cfg(test)]
#[path = "format_tests.rs"]
mod format_tests;

#[cfg(test)]
#[path = "layout_tests.rs"]
mod layout_tests;

#[cfg(test)]
#[path = "channel_tests.rs"]
mod channel_tests;

#[cfg(test)]
#[path = "playlist_tests.rs"]
mod playlist_tests;

#[cfg(test)]
#[path = "search_tests.rs"]
mod search_tests;

#[cfg(test)]
#[path = "subscriptions_tests.rs"]
mod subscriptions_tests;

#[cfg(test)]
#[path = "twitch_tests.rs"]
mod twitch_tests;

#[cfg(test)]
#[path = "urlenc_tests.rs"]
mod urlenc_tests;

#[cfg(test)]
#[path = "watch_tests.rs"]
mod watch_tests;

mod history;
mod history_page;

#[cfg(test)]
#[path = "history_page_tests.rs"]
mod history_page_tests;
