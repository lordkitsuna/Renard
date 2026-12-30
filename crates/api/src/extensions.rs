//! The extension names advertised by the `extensions` key of GET /config.
//!
//! One name per capability GROUP of routes beyond the upstream Piped API; the
//! list is sorted ascending and has no duplicates. A group is present only
//! when its routes really are (database-backed groups only with a database,
//! the RYD relay only when the relay is enabled).

use extractor::Extractor;

use crate::config::ApiState;

/// `/x/dash/{videoId}.mpd`: the server-generated DASH manifest.
pub const DASH_MANIFEST: &str = "dash-manifest";
/// `/x/chat/twitch/{login}`: Twitch chat as Server-Sent Events (web UI only),
/// with `/x/chat/twitch/{login}/assets` (badges and emotes) and
/// `/x/chat/twitch/vod/{id}` (a VOD's chat replay).
pub const CHAT: &str = "chat";
/// `/x/chat/twitch/{login}/send` plus the `/x/twitch` link routes: sending
/// Twitch chat as the signed-in viewer (only with a configured token key).
pub const CHAT_SEND: &str = "chatSend";
/// `/x/chat/youtube/{videoId}`: a live YouTube video's chat as Server-Sent
/// Events, read-only (web UI only); a finished stream's replay is
/// `/x/chat/youtube/replay/{videoId}`.
pub const YOUTUBE_CHAT: &str = "youtube-chat";
/// `/x/download/{videoId}/audio`: one audio stream of a video as a file
/// download (no muxing).
pub const AUDIO_DOWNLOAD: &str = "audio-download";
/// `/x/download/{videoId}/formats` and `/x/download/{videoId}/video`: the
/// video formats with their sizes, and one of them (no sound) as a file.
pub const VIDEO_DOWNLOAD: &str = "video-download";
/// `/x/app/v1/*`: the Android app's routes (sessions, feed, me,
/// notifications, progress, watch; needs a database).
pub const APP_V1: &str = "app-v1";
/// `/x/preferences`: the user's web UI preferences (needs a database).
pub const PREFERENCES: &str = "preferences";
/// `/x/feed-token`: the read-only feed token that opens `/feed/rss`
/// (needs a database).
pub const FEED_TOKEN: &str = "feed-token";
/// `/x/watch-report`: the web player's playback reports, sent on to
/// YouTube for a viewer who watches signed in.
pub const WATCH_REPORTS: &str = "watch-reports";
/// `/x/sabr-hold/{videoId}`: how long YouTube holds a SABR stream back
/// before its first media.
pub const SABR_HOLD: &str = "sabr-hold";
/// `/x/twitch/session`: the user's own Twitch session token for ad-free
/// viewing; needs a database and a configured sealing secret.
pub const TWITCH_SESSION: &str = "twitch-session";
/// `/x/transcript/{videoId}`: a video's transcript (one caption track as
/// timed lines, JSON).
pub const TRANSCRIPT: &str = "transcript";
/// `/x/api-keys`: per-user API keys with their own rate-limit bucket (needs a database).
pub const API_KEYS: &str = "apiKeys";
/// The /x/feed discovery endpoint with cursor paging.
pub const FEED: &str = "feed";
/// `/x/history`, `/x/history/settings`, `/x/history/{videoId}`: watch history (needs a database).
pub const HISTORY: &str = "history";
/// `GET /x/live` answers a `version` and waits for a change with `since` and
/// `wait` (long-poll, needs a database).
pub const LIVE_LONG_POLL: &str = "liveLongPoll";
/// YouTube streams that are live now are `kind: "live"` in `/x/feed` and
/// listed in `/x/live` (lib-6; needs a database).
pub const YOUTUBE_LIVE: &str = "youtubeLive";
/// Twitch items in `/x/feed` and `/x/live` carry artwork, finished
/// broadcasts become `vod` / `ended`, and `/x/feed/items` looks stored
/// items up (lib-4/5; needs a database).
pub const TWITCH_ARTWORK: &str = "twitchArtwork";
/// `/x/subscriptions` carries refreshed `name`, `avatar`, `banner` and
/// `description` per channel (lib-3; needs a database).
pub const CHANNEL_META: &str = "channelMeta";
/// `/x/feed` and `/x/streams` report `membersOnly` / `ageRestricted`, and
/// playback errors carry a `reason` (lib-1/2; needs a database).
pub const ITEM_FLAGS: &str = "itemFlags";
/// `/x/live`: the followed Twitch channels that are live right now (needs a database).
pub const LIVE: &str = "live";
/// `/x/hls/{videoId}.m3u8`, `/x/hls/{videoId}/{itag}.m3u8`: HLS master and byte-range media playlists.
pub const HLS: &str = "hls";
/// `/v1/*` and `/meta`: the LibreTube sync API (account routes need a database).
pub const LTSYNC_V1: &str = "ltsync-v1";
/// `/search` music filters (`music_songs`, `music_videos`, `music_albums`, `music_playlists`, `music_artists`).
pub const MUSIC_SEARCH: &str = "music-search";
/// `/x/playlist-prefs`, `/x/playlist-prefs/{playlistId}`: playlist preferences (needs a database).
pub const PLAYLIST_PREFS: &str = "playlist-prefs";
/// Dislike data merged into `/streams/{videoId}` by the Return YouTube Dislike relay.
pub const RYD: &str = "ryd";
/// `/sponsors/{videoId}`: the SponsorBlock relay.
pub const SPONSORBLOCK_RELAY: &str = "sponsorblock-relay";
/// `/x/streams/{service}/{id}`: stream metadata with feed fields (YouTube
/// videos and live Twitch channels).
pub const STREAMS_DETAIL: &str = "streamsDetail";
/// `/x/subscriptions`: the user's subscriptions with availability flags,
/// `/x/subscriptions/{service}/{id}` to remove one and `/x/import/twitch`
/// to import Twitch follows (needs a database).
pub const SUBSCRIPTIONS: &str = "subscriptions";
/// `/x/import/subscriptions`, `/x/export/subscriptions`: subscription import/export (needs a database).
pub const SUBSCRIPTIONS_IO: &str = "subscriptions-io";
/// The web UI under `/ui`.
pub const WEB_UI: &str = "web-ui";
/// `/x/streams/twitch/vod/{id}`, `/x/hls/twitch/vod/…` and
/// `/x/channels/twitch/{login}/videos`: Twitch VOD playback and listings.
pub const TWITCH_VODS: &str = "twitchVods";
/// YouTube-style site URLs (`/watch`, `/shorts`, `/live`, `/embed`, `/v`,
/// `/playlist`, `/results`, `/@handle`) that redirect to the web UI pages.
pub const YOUTUBE_URLS: &str = "youtube-urls";
/// `/x/youtube/cookies`: a signed-in user's own YouTube cookies (store,
/// status, remove, test); needs a database and a configured sealing secret.
pub const YOUTUBE_COOKIES: &str = "youtubeCookies";

/// The extension names for `has_db`, `ryd_enabled` and `twitch_send_enabled`,
/// sorted ascending and without duplicates.
pub fn extension_names(
    has_db: bool,
    ryd_enabled: bool,
    twitch_send_enabled: bool,
) -> Vec<&'static str> {
    let mut names = vec![
        AUDIO_DOWNLOAD,
        DASH_MANIFEST,
        CHAT,
        YOUTUBE_CHAT,
        HLS,
        MUSIC_SEARCH,
        SABR_HOLD,
        SPONSORBLOCK_RELAY,
        STREAMS_DETAIL,
        TRANSCRIPT,
        TWITCH_VODS,
        VIDEO_DOWNLOAD,
        WATCH_REPORTS,
        WEB_UI,
        YOUTUBE_URLS,
    ];
    if ryd_enabled {
        names.push(RYD);
    }
    if twitch_send_enabled {
        names.push(CHAT_SEND);
    }
    if has_db {
        names.extend([
            API_KEYS,
            APP_V1,
            CHANNEL_META,
            FEED,
            FEED_TOKEN,
            HISTORY,
            ITEM_FLAGS,
            LIVE,
            LIVE_LONG_POLL,
            LTSYNC_V1,
            PLAYLIST_PREFS,
            PREFERENCES,
            SUBSCRIPTIONS,
            SUBSCRIPTIONS_IO,
            TWITCH_ARTWORK,
            YOUTUBE_LIVE,
        ]);
    }
    names.sort_unstable();
    names.dedup();
    names
}

/// The extension names of the running API, for the `extensions` key.
pub fn extensions<E>(state: &ApiState<E>) -> Vec<&'static str>
where
    E: Extractor + Send + Sync + 'static,
{
    let names = with_youtube_cookies(
        extension_names(
            state.db.is_some(),
            state.ryd.enabled(),
            state.twitch_send.is_some(),
        ),
        state.db.is_some() && state.youtube_cookies.enabled(),
    );
    with_twitch_session(names, state.db.is_some() && state.twitch_sessions.enabled())
}

/// Adds [`TWITCH_SESSION`] to `names` when its route is on (a database and
/// a sealing key), keeping the list sorted and unique.
pub fn with_twitch_session(mut names: Vec<&'static str>, enabled: bool) -> Vec<&'static str> {
    if enabled {
        names.push(TWITCH_SESSION);
        names.sort_unstable();
        names.dedup();
    }
    names
}

/// Adds [`YOUTUBE_COOKIES`] to `names` when the cookie routes are on (a
/// database and a sealing key), keeping the list sorted and unique.
pub fn with_youtube_cookies(mut names: Vec<&'static str>, enabled: bool) -> Vec<&'static str> {
    if enabled {
        names.push(YOUTUBE_COOKIES);
        names.sort_unstable();
        names.dedup();
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_kebab(name: &str) {
        let parts: Vec<&str> = name.split('-').collect();
        assert!(
            parts.iter().all(|part| !part.is_empty()),
            "{name} has empty kebab parts"
        );
        assert!(
            parts.iter().all(|part| part
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())),
            "{name} is not lowercase kebab-case"
        );
    }

    #[test]
    fn extensions_are_sorted_unique_kebab() {
        for (has_db, ryd_enabled, twitch_send) in [
            (true, true, true),
            (true, true, false),
            (true, false, false),
            (false, true, true),
            (false, false, false),
        ] {
            let names =
                with_youtube_cookies(extension_names(has_db, ryd_enabled, twitch_send), has_db);
            assert!(
                names.windows(2).all(|pair| pair[0] < pair[1]),
                "names are sorted ascending: {names:?}"
            );
            assert!(
                names.len()
                    == names
                        .iter()
                        .collect::<std::collections::BTreeSet<_>>()
                        .len(),
                "names are unique: {names:?}"
            );
            for name in &names {
                // `streamsDetail`, `apiKeys` and `twitchVods` are camelCase
                // by their contracts.
                if *name == STREAMS_DETAIL
                    || *name == API_KEYS
                    || *name == TWITCH_VODS
                    || *name == CHAT_SEND
                    || *name == YOUTUBE_COOKIES
                    || *name == ITEM_FLAGS
                    || *name == CHANNEL_META
                    || *name == TWITCH_ARTWORK
                    || *name == YOUTUBE_LIVE
                    || *name == LIVE_LONG_POLL
                {
                    continue;
                }
                assert_kebab(name);
            }
        }
    }

    #[test]
    fn extensions_without_database_omit_account_groups() {
        let names = extension_names(false, true, false);
        for missing in [HISTORY, LTSYNC_V1, PLAYLIST_PREFS, SUBSCRIPTIONS_IO] {
            assert!(
                !names.contains(&missing),
                "{missing} is not advertised without a database"
            );
        }
        for present in [
            DASH_MANIFEST,
            HLS,
            MUSIC_SEARCH,
            RYD,
            SPONSORBLOCK_RELAY,
            WEB_UI,
            YOUTUBE_URLS,
        ] {
            assert!(
                names.contains(&present),
                "{present} is advertised without a database"
            );
        }
        let with_db = extension_names(true, true, false);
        for name in [HISTORY, LTSYNC_V1, PLAYLIST_PREFS, SUBSCRIPTIONS_IO] {
            assert!(
                with_db.contains(&name),
                "{name} is advertised with a database"
            );
        }
    }

    #[test]
    fn chat_send_is_advertised_only_with_a_sender() {
        assert!(
            !extension_names(true, false, false).contains(&CHAT_SEND),
            "chatSend is not advertised without a configured sender"
        );
        let names = extension_names(true, false, true);
        assert!(
            names.contains(&CHAT_SEND),
            "chatSend is advertised with a sender, database or not"
        );
        assert!(
            extension_names(false, false, true).contains(&CHAT_SEND),
            "chatSend does not need a database flag"
        );
    }

    #[test]
    fn twitch_session_is_added_only_when_on() {
        let base = extension_names(true, false, false);
        assert!(
            !with_twitch_session(base.clone(), false).contains(&TWITCH_SESSION),
            "off without a database and a sealing key"
        );
        let on = with_twitch_session(base, true);
        assert!(on.contains(&TWITCH_SESSION), "on with them: {on:?}");
        assert!(
            on.windows(2).all(|pair| pair[0] < pair[1]),
            "still sorted: {on:?}"
        );
    }

    #[test]
    fn youtube_cookies_are_added_only_when_on() {
        let base = extension_names(true, false, false);
        assert!(!with_youtube_cookies(base.clone(), false).contains(&YOUTUBE_COOKIES));
        let on = with_youtube_cookies(base, true);
        assert!(on.contains(&YOUTUBE_COOKIES));
        assert!(
            on.windows(2).all(|pair| pair[0] < pair[1]),
            "still sorted: {on:?}"
        );
    }
}
