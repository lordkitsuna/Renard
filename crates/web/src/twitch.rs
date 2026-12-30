//! The Twitch watch pages (`/ui/tw/{login}` and `/ui/tw/v/{id}`).
//!
//! The live page renders the channel's live row (the poller's, or Twitch's
//! own answer for a channel the user does not follow): LIVE badge, title,
//! viewers, start time, and a player slot carrying the login. It fetches
//! no stream data itself: the player script (`/ui/static/twitch.js`) calls
//! `/x/streams/twitch/{login}` and starts Shaka with the proxied master
//! playlist. A channel that is not live gets a short "not live" page
//! instead of a player, and an unusable login renders a plain
//! not-found page. Below the player or the offline notice both variants of
//! the page list the channel's past broadcasts (from the VOD source), each
//! linking to the VOD page.
//!
//! The VOD page (`/ui/tw/v/{id}`) shows the VOD's metadata (title, channel,
//! broadcast date, length, the retention notice, the muted-audio notice)
//! and a player slot carrying the VOD id; the same island plays the
//! rewritten VOD master. Unknown or deleted VODs get a friendly not-found
//! page, and a throttling upstream gets a retry page.

use maud::{Markup, html};
use time::OffsetDateTime;
use time::format_description::FormatItem;
use time::macros::format_description;

use crate::SessionView;
use crate::format::{format_count, format_duration};
use crate::layout::layout;
use crate::urlenc::url_encode;

/// The calendar-date text the pages show ("2026-11-14").
const DATE_FORMAT: &[FormatItem<'_>] = format_description!("[year]-[month]-[day]");

/// One row of the poller's live table, already joined with the channel
/// name. The web layer takes its own copy so it does not depend on the
/// database types.
#[derive(Clone, Debug)]
pub struct TwitchLiveView {
    pub login: String,
    pub name: String,
    pub title: String,
    pub viewers: i64,
    pub started_ms: i64,
}

/// One VOD of the "Past broadcasts" list.
#[derive(Clone, Debug)]
pub struct TwitchVodRow {
    pub id: String,
    pub title: String,
    pub created_ms: Option<i64>,
    pub length_seconds: Option<i64>,
    pub views: Option<i64>,
    /// The thumbnail, already routed through the image proxy.
    pub thumbnail: Option<String>,
}

/// One page of the "Past broadcasts" list.
#[derive(Clone, Debug)]
pub struct TwitchVodsView {
    pub rows: Vec<TwitchVodRow>,
    pub next_cursor: Option<String>,
}

/// The watch page of one VOD, as the VOD source described it.
#[derive(Clone, Debug)]
pub struct TwitchVodView {
    pub id: String,
    pub title: String,
    pub channel_login: String,
    pub created_ms: i64,
    pub expires_ms: i64,
    pub length_seconds: Option<i64>,
    /// Whether Twitch reports muted segments (copyrighted audio).
    pub muted: bool,
}

/// The versioned URL of the player island. `ui.js` loads it into the slot
/// on `htmx:afterSettle`; the island then mounts itself.
fn player_src() -> String {
    format!("/ui/static/twitch.js?v={}", crate::assets::twitch_hash())
}

/// The versioned URL of the vendored Shaka Player, carried on the slot as
/// `data-twitch-shaka-src` for the island to load: the bare URL is served
/// `no-cache` without a validator, so every page load fetched it again.
fn shaka_src() -> String {
    format!("/ui/static/shaka.js?v={}", crate::assets::shaka_hash())
}

/// The versioned URL of the live-chat island. The chat section carries it
/// as a `data-island-src` marker (htmx strips `<script>` from boosted
/// swaps), which ui.js loads on the first page with chat, offline pages
/// included; after that the island re-mounts itself on every swap.
fn chat_src() -> String {
    format!("/ui/static/chat.js?v={}", crate::assets::chat_hash())
}

/// The read-only chat panel of a channel page. `emote_base` is the image
/// proxy base, present only when URLs need no signature; without it the
/// chat island renders emotes as their text. The panel is identical for
/// live and offline pages: a channel's chat exists even when the stream
/// does not.
fn chat_section(login: &str, emote_base: Option<&str>, send: Option<&Markup>) -> Markup {
    let chat_url = format!("/x/chat/twitch/{}", url_encode(login));
    let assets_url = format!("{chat_url}/assets");
    chat_panel(
        "twitch-chat",
        &chat_url,
        (Some(&assets_url), emote_base),
        send,
    )
}

/// The live chat panel `chat.js` mounts on (`.twitch-chat[data-chat-url]`,
/// the class every chat panel carries): `class` adds the page's own class,
/// `assets_url` the badge/third-party emote route (Twitch only), and
/// `emote_base` the unsigned image proxy base for Twitch emotes, and
/// `send` the send box under the messages (Twitch, linked viewers).
pub(crate) fn chat_panel(
    class: &str,
    chat_url: &str,
    (assets_url, emote_base): (Option<&str>, Option<&str>),
    send: Option<&Markup>,
) -> Markup {
    let class = if class == "twitch-chat" {
        class.to_owned()
    } else {
        format!("twitch-chat {class}")
    };
    let inner = html! {
        header class="chat-head" {
            h2 class="chat-title" { "Chat" }
            span class="chat-room-tags" data-chat-tags {}
            span class="chat-status" data-chat-status { "connecting\u{2026}" }
            button class="chat-toggle" type="button" data-chat-toggle { "Hide" }
        }
        div class="chat-body" {
            div class="chat-list" data-chat-list role="log" aria-live="polite" {}
            button class="chat-new" type="button" data-chat-new {}
            @if let Some(send) = send { (send) }
        }
        span hidden data-island-src=(chat_src()) {}
    };
    // The island hides the button on mount; without JS it stays empty.
    html! {
        section class=(class) data-chat-url=(chat_url)
            data-chat-assets-url=[assets_url]
            data-chat-proxy-base=[emote_base] { (inner) }
    }
}

/// The read-only chat replay panel of a VOD page. The VOD page knows the
/// broadcaster login, so third-party emotes are available through the
/// channel's assets route; when the login is unknown (GQL gave none) the
/// assets attribute is omitted and the panel skips third-party emotes.
/// The message look and the Hide toggle match the live panel; `chat.js`
/// switches to replay mode on the `data-chat-replay-url` attribute.
fn chat_replay_section(vod: &TwitchVodView) -> Markup {
    let replay_url = format!("/x/chat/twitch/vod/{}", url_encode(&vod.id));
    let assets_url = (!vod.channel_login.is_empty())
        .then(|| format!("/x/chat/twitch/{}/assets", url_encode(&vod.channel_login)));
    chat_replay_panel("twitch-chat-replay", &replay_url, assets_url.as_deref())
}

/// A chat replay panel (`chat.js` replay mode, synced to the page's
/// `#player-slot video`): `class` adds the page's own class, `assets_url`
/// the Twitch badge/emote route when there is one.
pub(crate) fn chat_replay_panel(class: &str, replay_url: &str, assets_url: Option<&str>) -> Markup {
    let inner = html! {
        header class="chat-head" {
            h2 class="chat-title" { "Chat replay" }
            span class="chat-room-tags" data-chat-tags {}
            span class="chat-status" data-chat-status { "loading\u{2026}" }
            button class="chat-toggle" type="button" data-chat-toggle { "Hide" }
        }
        div class="chat-body" {
            div class="chat-list" data-chat-list role="log" aria-live="polite" {}
            button class="chat-new" type="button" data-chat-new {}
        }
        span hidden data-island-src=(chat_src()) {}
    };
    html! {
        section class=(format!("twitch-chat {class}"))
            data-chat-replay-url=(replay_url)
            data-chat-assets-url=[assets_url] { (inner) }
    }
}

/// The calendar date of a millisecond timestamp, or nothing when the
/// timestamp is outside the range the formatter can print.
fn date_text(ms: i64) -> Option<String> {
    let moment =
        OffsetDateTime::from_unix_timestamp_nanos(i128::from(ms).saturating_mul(1_000_000)).ok()?;
    moment.format(DATE_FORMAT).ok()
}

/// The length text of a duration in seconds ("1:23:45"), if known.
fn length_text(seconds: Option<i64>) -> Option<String> {
    let seconds = seconds.and_then(|seconds| u64::try_from(seconds).ok())?;
    Some(format_duration(seconds))
}

/// The "Past broadcasts" section under the player or the offline notice.
/// Nothing at all is rendered when the list could not be loaded: the page
/// degrades to its old self rather than showing a broken list.
fn render_vods(login: &str, vods: &TwitchVodsView) -> Markup {
    let now = OffsetDateTime::now_utc();
    let items: Vec<Markup> = vods
        .rows
        .iter()
        .map(|row| {
            let url = format!("/ui/tw/v/{}", url_encode(&row.id));
            let thumbnail: Option<Markup> = row.thumbnail.as_deref().map(|src| {
                html! {
                    a class="card-thumb" href=(url) tabindex="-1" aria-hidden="true" {
                        img class="vod-thumb" src=(src) alt="" loading="lazy" width="320" height="180" ;
                    }
                }
            });
            let when: Option<Markup> = row.created_ms.and_then(|ms| {
                let nanos = i128::from(ms).saturating_mul(1_000_000);
                let moment = OffsetDateTime::from_unix_timestamp_nanos(nanos).ok()?;
                let exact = date_text(ms).unwrap_or_default();
                Some(html! {
                    span class="vod-date" title=(exact) { (crate::format::time_ago(moment, now)) }
                })
            });
            let length: Option<Markup> = length_text(row.length_seconds)
                .map(|length| html! { span class="badge vod-length" { (length) } });
            let views: Option<Markup> =
                row.views.map(|views| html! { span { (format_viewers(views)) " views" } });
            html! {
                article class="card vod-item" {
                    @if let Some(thumbnail) = thumbnail { (thumbnail) }
                    div class="card-body" {
                        h3 class="card-title" { a class="vod-title" href=(url) { (row.title) } }
                        div class="card-meta" {
                            @if let Some(length) = length { (length) }
                            @if let Some(when) = when { (when) }
                            @if let Some(views) = views { (views) }
                        }
                    }
                }
            }
        })
        .collect();
    let load_more: Option<Markup> = vods.next_cursor.as_deref().map(|cursor| {
        let url = format!("/ui/tw/{}?cursor={}", url_encode(login), url_encode(cursor));
        html! { p class="vod-load-more" { a class="button-link" href=(url) { "Load more" } } }
    });
    html! {
        section class="twitch-vods" {
            h2 { "Past broadcasts" }
            div class="results vod-list" {
                @for item in &items { (item) }
            }
            @if let Some(load_more) = load_more { (load_more) }
        }
    }
}

/// The broadcasts section, only when there is something to show.
fn vods_section(login: &str, vods: Option<&TwitchVodsView>) -> Markup {
    match vods.filter(|vods| !vods.rows.is_empty()) {
        Some(vods) => render_vods(login, vods),
        None => html! {},
    }
}

fn render_body(
    live: &TwitchLiveView,
    vods: Option<&TwitchVodsView>,
    emote_base: Option<&str>,
    send: Option<&Markup>,
) -> Markup {
    html! {
        div class="twitch-watch" {
            header class="twitch-watch-head" {
                span class="badge badge-live" { "LIVE" }
                h1 { (live.name) " — " (live.title) }
                p class="twitch-watch-meta" {
                    (format_viewers(live.viewers)) " viewers"
                    " · streaming since "
                    span class="live-since" data-start-ms=(live.started_ms) {}
                }
            }
            div class="twitch-live-row" {
                div id="player-slot" class="player-slot"
                    data-player-src=(player_src()) data-twitch-shaka-src=(shaka_src())
                    data-twitch-login=(live.login) {}
                (chat_section(&live.login, emote_base, send))
            }
            (vods_section(&live.login, vods))
        }
    }
}

fn render_offline(
    login: &str,
    vods: Option<&TwitchVodsView>,
    emote_base: Option<&str>,
    send: Option<&Markup>,
) -> Markup {
    html! {
        div class="twitch-watch" {
            h1 { (login) }
            p class="twitch-watch-meta" {
                "This channel is not live right now. "
                a href=(format!("https://www.twitch.tv/{}", url_encode(login)))
                    rel="noreferrer noopener" {
                    "Open on Twitch"
                }
            }
            // Offline, the past broadcasts come first; the chat (still
            // useful between streams) follows them (ux-2).
            (vods_section(login, vods))
            div class="twitch-live-row twitch-offline-chat" {
                (chat_section(login, emote_base, send))
            }
        }
    }
}

/// Compact viewer counts the way the rest of the UI does ("12.3K").
fn format_viewers(count: i64) -> String {
    format_count(count.unsigned_abs())
}

/// The body of a VOD page: the metadata line, the retention and muted
/// notices, and the player slot carrying the VOD id.
fn render_vod_body(vod: &TwitchVodView) -> Markup {
    let channel_url = format!("/ui/tw/{}", url_encode(&vod.channel_login));
    let created: Option<Markup> = date_text(vod.created_ms).map(|date| {
        html! {
            span class="vod-broadcast-date" { "broadcast on " (date) }
        }
    });
    let length: Option<Markup> = length_text(vod.length_seconds)
        .map(|length| html! { span class="vod-length" { (length) } });
    let expires: Option<Markup> = date_text(vod.expires_ms).map(|date| {
        html! {
            p class="vod-expires" {
                "This broadcast is expected to be available until " (date) "."
            }
        }
    });
    html! {
        div class="twitch-watch twitch-vod" {
            header class="twitch-watch-head" {
                h1 { (vod.title) }
                p class="twitch-watch-meta" {
                    a class="twitch-channel-link" href=(channel_url) { (vod.channel_login) }
                    @if let Some(created) = created { " · " (created) }
                    @if let Some(length) = length { " · " (length) }
                }
            }
            @if let Some(expires) = expires { (expires) }
            @if vod.muted {
                p class="vod-muted" {
                    "Parts of this broadcast have their audio muted."
                }
            }
            div class="twitch-live-row" {
                div id="player-slot" class="player-slot"
                    data-player-src=(player_src()) data-twitch-shaka-src=(shaka_src())
                    data-twitch-vod=(vod.id) {}
                (chat_replay_section(vod))
            }
        }
    }
}

/// Render the watch page for a live channel. `emote_base` is the image
/// proxy base for chat emotes, `None` when proxied URLs need a signature
/// the browser cannot produce.
#[cfg(test)]
pub(crate) fn render(
    live: &TwitchLiveView,
    vods: Option<&TwitchVodsView>,
    session: Option<&SessionView>,
    emote_base: Option<&str>,
) -> String {
    render_with_send(live, vods, session, emote_base, None)
}

/// [`render`] with the chat send box (`send`) under the messages.
pub(crate) fn render_with_send(
    live: &TwitchLiveView,
    vods: Option<&TwitchVodsView>,
    session: Option<&SessionView>,
    emote_base: Option<&str>,
    send: Option<&Markup>,
) -> String {
    layout(
        &format!("{} — live", live.name),
        session,
        "",
        render_body(live, vods, emote_base, send),
    )
    .into_string()
}

/// Render the short page for a login the live table does not know. The
/// chat panel is on it too: chat is live even when the stream is not.
#[cfg(test)]
pub(crate) fn render_offline_page(
    login: &str,
    vods: Option<&TwitchVodsView>,
    session: Option<&SessionView>,
    emote_base: Option<&str>,
) -> String {
    render_offline_with_send(login, vods, session, emote_base, None)
}

/// [`render_offline_page`] with the chat send box (`send`).
pub(crate) fn render_offline_with_send(
    login: &str,
    vods: Option<&TwitchVodsView>,
    session: Option<&SessionView>,
    emote_base: Option<&str>,
    send: Option<&Markup>,
) -> String {
    layout(
        &format!("{login} — Twitch"),
        session,
        "",
        render_offline(login, vods, emote_base, send),
    )
    .into_string()
}

/// Render the page for a login the router refuses to route.
pub(crate) fn render_not_found(session: Option<&SessionView>) -> String {
    layout(
        "Not found",
        session,
        "",
        html! {
            h1 { "Not found" }
            p { "That is not a Twitch channel login." }
        },
    )
    .into_string()
}

/// Render the VOD watch page.
pub(crate) fn render_vod(vod: &TwitchVodView, session: Option<&SessionView>) -> String {
    layout(
        &format!("{} — Twitch", vod.title),
        session,
        "",
        render_vod_body(vod),
    )
    .into_string()
}

/// Render the page for a VOD that does not exist (or was deleted).
pub(crate) fn render_vod_not_found(session: Option<&SessionView>) -> String {
    layout(
        "Not found",
        session,
        "",
        html! {
            h1 { "Not found" }
            p { "That Twitch video does not exist. It may have been deleted." }
        },
    )
    .into_string()
}

/// Render the retry page for a VOD request Twitch would not answer now.
pub(crate) fn render_vod_unavailable(session: Option<&SessionView>) -> String {
    layout(
        "Twitch is busy",
        session,
        "",
        html! {
            h1 { "Twitch is busy right now" }
            p { "We could not reach Twitch for this video. Please try again in a minute." }
        },
    )
    .into_string()
}
