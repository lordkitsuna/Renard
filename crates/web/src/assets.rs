//! The embedded stylesheet, the vendored htmx, the player island, and
//! their static-asset handlers.

use std::collections::HashMap;
use std::sync::OnceLock;

use axum::extract::Query;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};

/// The embedded stylesheet, served at `/ui/static/app.css`.
pub const CSS: &str = include_str!("../assets/app.css");

/// The vendored htmx 2.0.4 (`0BSD`, see `assets/HTMX.txt`), served at
/// `/ui/static/htmx.min.js`.
pub const HTMX: &str = include_str!("../assets/htmx.min.js");

/// The hand-written player island, served at `/ui/static/player.js`.
pub const PLAYER: &str = include_str!("../assets/player.js");

/// The hand-written Twitch live player island, served at
/// `/ui/static/twitch.js`.
pub const TWITCH: &str = include_str!("../assets/twitch.js");

/// The read-only Twitch live-chat island, served at `/ui/static/chat.js`.
pub const CHAT: &str = include_str!("../assets/chat.js");

/// The sleep timer + audio-only island, served at
/// `/ui/static/player-extras.js`.
pub const PLAYER_EXTRAS: &str = include_str!("../assets/player-extras.js");

/// The SponsorBlock + chapters island, served at `/ui/static/player-sb.js`.
pub const PLAYER_SB: &str = include_str!("../assets/player-sb.js");

/// The persistent mini-player island, served at `/ui/static/player-mini.js`.
pub const PLAYER_MINI: &str = include_str!("../assets/player-mini.js");

/// The watch-history recorder island, served at `/ui/static/player-history.js`.
pub const PLAYER_HISTORY: &str = include_str!("../assets/player-history.js");

/// The vendored shaka-player 5.3.4 (`Apache-2.0`, see `assets/SHAKA.txt`),
/// served at `/ui/static/shaka.js`.
pub const SHAKA: &str = include_str!("../assets/shaka-player.compiled.js");

/// The site-wide UI loader, served at `/ui/static/ui.js`.
pub const UI: &str = include_str!("../assets/ui.js");

/// The stylesheet version hash for the `?v=` query parameter: the first 16
/// hex characters of the sha256 of [`CSS`], computed once at startup with
/// [`auth::hash_token`], the same sha256 helper the account system uses.
pub fn css_hash() -> &'static str {
    static HASH: OnceLock<String> = OnceLock::new();
    HASH.get_or_init(|| first16(CSS))
}

/// The htmx version hash for the `?v=` query parameter: the same
/// first-16-hex sha256 scheme as [`css_hash`], of [`HTMX`].
pub fn htmx_hash() -> &'static str {
    static HASH: OnceLock<String> = OnceLock::new();
    HASH.get_or_init(|| first16(HTMX))
}

/// The player version hash for the `?v=` query parameter: the same
/// first-16-hex sha256 scheme as [`css_hash`], of [`PLAYER`].
pub fn player_hash() -> &'static str {
    static HASH: OnceLock<String> = OnceLock::new();
    HASH.get_or_init(|| first16(PLAYER))
}

/// The player-sb version hash for the `?v=` query parameter: the same
/// first-16-hex sha256 scheme as [`css_hash`], of [`PLAYER_SB`].
pub fn player_sb_hash() -> &'static str {
    static HASH: OnceLock<String> = OnceLock::new();
    HASH.get_or_init(|| first16(PLAYER_SB))
}

/// The player-extras version hash for the `?v=` query parameter: the same
/// first-16-hex sha256 scheme as [`css_hash`], of [`PLAYER_EXTRAS`].
pub fn player_extras_hash() -> &'static str {
    static HASH: OnceLock<String> = OnceLock::new();
    HASH.get_or_init(|| first16(PLAYER_EXTRAS))
}

/// The player-mini version hash for the `?v=` query parameter: the same
/// first-16-hex sha256 scheme as [`css_hash`], of [`PLAYER_MINI`].
pub fn player_mini_hash() -> &'static str {
    static HASH: OnceLock<String> = OnceLock::new();
    HASH.get_or_init(|| first16(PLAYER_MINI))
}

/// The player-history version hash for the `?v=` query parameter: the same
/// first-16-hex sha256 scheme as [`css_hash`], of [`PLAYER_HISTORY`].
pub fn player_history_hash() -> &'static str {
    static HASH: OnceLock<String> = OnceLock::new();
    HASH.get_or_init(|| first16(PLAYER_HISTORY))
}

/// The shaka version hash for the `?v=` query parameter: the same
/// first-16-hex sha256 scheme as [`css_hash`], of [`SHAKA`].
pub fn shaka_hash() -> &'static str {
    static HASH: OnceLock<String> = OnceLock::new();
    HASH.get_or_init(|| first16(SHAKA))
}

/// The UI loader version hash for the `?v=` query parameter: the same
/// first-16-hex sha256 scheme as [`css_hash`], of [`UI`].
pub fn ui_hash() -> &'static str {
    static HASH: OnceLock<String> = OnceLock::new();
    HASH.get_or_init(|| first16(UI))
}

/// The Twitch island version hash for the `?v=` query parameter: the same
/// first-16-hex sha256 scheme as [`css_hash`], of [`TWITCH`].
pub fn twitch_hash() -> &'static str {
    static HASH: OnceLock<String> = OnceLock::new();
    HASH.get_or_init(|| first16(TWITCH))
}

/// The chat island version hash for the `?v=` query parameter: the same
/// first-16-hex sha256 scheme as [`css_hash`], of [`CHAT`].
pub fn chat_hash() -> &'static str {
    static HASH: OnceLock<String> = OnceLock::new();
    HASH.get_or_init(|| first16(CHAT))
}

/// The first 16 hex characters of the sha256 of `content`, computed with
/// [`auth::hash_token`], the same sha256 helper the account system uses.
fn first16(content: &str) -> String {
    let digest = auth::hash_token(content);
    let mut hex = String::with_capacity(16);
    for byte in digest.iter().take(8) {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

/// `GET /ui/static/app.css`: the embedded stylesheet; `Cache-Control` is
/// immutable only when the `?v=` parameter matches [`css_hash`].
pub async fn static_css(query: Query<HashMap<String, String>>) -> Response {
    let cache = if query.get("v").is_some_and(|v| v == css_hash()) {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/css; charset=utf-8"),
            (header::CACHE_CONTROL, cache),
        ],
        CSS,
    )
        .into_response()
}

/// `GET /ui/static/htmx.min.js`: the vendored htmx; `Cache-Control` is
/// immutable only when the `?v=` parameter matches [`htmx_hash`].
pub async fn static_htmx(query: Query<HashMap<String, String>>) -> Response {
    let cache = if query.get("v").is_some_and(|v| v == htmx_hash()) {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, cache),
        ],
        HTMX,
    )
        .into_response()
}

/// `GET /ui/static/shaka.js`: the vendored Shaka Player; `Cache-Control` is
/// immutable only when the `?v=` parameter matches [`shaka_hash`].
pub async fn static_shaka(query: Query<HashMap<String, String>>) -> Response {
    let cache = if query.get("v").is_some_and(|v| v == shaka_hash()) {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, cache),
        ],
        SHAKA,
    )
        .into_response()
}

/// `GET /ui/static/player.js`: the player island; `Cache-Control` is
/// immutable only when the `?v=` parameter matches [`player_hash`].
pub async fn static_player(query: Query<HashMap<String, String>>) -> Response {
    let cache = if query.get("v").is_some_and(|v| v == player_hash()) {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, cache),
        ],
        PLAYER,
    )
        .into_response()
}

/// `GET /ui/static/player-sb.js`: the SponsorBlock + chapters island;
/// `Cache-Control` is immutable only when the `?v=` parameter matches
/// [`player_sb_hash`].
pub async fn static_player_sb(query: Query<HashMap<String, String>>) -> Response {
    let cache = if query.get("v").is_some_and(|v| v == player_sb_hash()) {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, cache),
        ],
        PLAYER_SB,
    )
        .into_response()
}

/// `GET /ui/static/player-extras.js`: the sleep timer + audio-only
/// island; `Cache-Control` is immutable only when the `?v=` parameter
/// matches [`player_extras_hash`].
pub async fn static_player_extras(query: Query<HashMap<String, String>>) -> Response {
    let cache = if query.get("v").is_some_and(|v| v == player_extras_hash()) {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, cache),
        ],
        PLAYER_EXTRAS,
    )
        .into_response()
}

/// `GET /ui/static/player-mini.js`: the persistent mini-player island;
/// `Cache-Control` is immutable only when the `?v=` parameter matches
/// [`player_mini_hash`].
pub async fn static_player_mini(query: Query<HashMap<String, String>>) -> Response {
    let cache = if query.get("v").is_some_and(|v| v == player_mini_hash()) {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, cache),
        ],
        PLAYER_MINI,
    )
        .into_response()
}

/// `GET /ui/static/player-history.js`: the watch-history recorder island;
/// `Cache-Control` is immutable only when the `?v=` parameter matches
/// [`player_history_hash`].
pub async fn static_player_history(query: Query<HashMap<String, String>>) -> Response {
    let cache = if query.get("v").is_some_and(|v| v == player_history_hash()) {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, cache),
        ],
        PLAYER_HISTORY,
    )
        .into_response()
}

/// `GET /ui/static/ui.js`: the site-wide UI loader; `Cache-Control` is
/// immutable only when the `?v=` parameter matches [`ui_hash`].
pub async fn static_ui(query: Query<HashMap<String, String>>) -> Response {
    let cache = if query.get("v").is_some_and(|v| v == ui_hash()) {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, cache),
        ],
        UI,
    )
        .into_response()
}

/// `GET /ui/static/twitch.js`: the Twitch watch-player island;
/// `Cache-Control` is immutable only when the `?v=` parameter matches
/// [`twitch_hash`].
pub async fn static_twitch(query: Query<HashMap<String, String>>) -> Response {
    let cache = if query.get("v").is_some_and(|v| v == twitch_hash()) {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, cache),
        ],
        TWITCH,
    )
        .into_response()
}

/// `GET /ui/static/chat.js`: the read-only Twitch live-chat island;
/// `Cache-Control` is immutable only when the `?v=` parameter matches
/// [`chat_hash`].
pub async fn static_chat(query: Query<HashMap<String, String>>) -> Response {
    let cache = if query.get("v").is_some_and(|v| v == chat_hash()) {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, cache),
        ],
        CHAT,
    )
        .into_response()
}
