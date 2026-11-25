//! The minimal Twitch watch page (`/ui/tw/{login}`).
//!
//! The page renders only what the database already knows about the channel
//! (the poller's live row): LIVE badge, title, viewers, game, start time,
//! and a player slot carrying the login. It fetches nothing itself: the
//! player script (`/ui/static/twitch.js`) calls `/x/streams/twitch/{login}`
//! and starts Shaka with the proxied master playlist. A channel the poller
//! has never seen as live gets a short "not live" page instead of a player,
//! and an unusable login renders a plain not-found page.

use maud::{Markup, html};

use crate::SessionView;
use crate::format::format_count;
use crate::layout::layout;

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

/// The versioned URL of the player island. `ui.js` loads it into the slot
/// on `htmx:afterSettle`; the island then mounts itself.
fn player_src() -> String {
    format!("/ui/static/twitch.js?v={}", crate::assets::twitch_hash())
}

fn render_body(live: &TwitchLiveView) -> Markup {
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
            div id="player-slot" class="player-slot"
                data-player-src=(player_src()) data-twitch-login=(live.login) {}
        }
    }
}

fn render_offline(login: &str) -> Markup {
    html! {
        div class="twitch-watch" {
            h1 { (login) }
            p class="twitch-watch-meta" {
                "This channel is not live right now. "
                a href=(format!("/ui/search?q={}", crate::urlenc::url_encode(login))) {
                    "Search for it"
                }
            }
        }
    }
}

/// Compact viewer counts the way the rest of the UI does ("12.3K").
fn format_viewers(count: i64) -> String {
    format_count(count.unsigned_abs())
}

/// Render the watch page for a live channel.
pub(crate) fn render(live: &TwitchLiveView, session: Option<&SessionView>) -> String {
    layout(
        &format!("{} — live", live.name),
        session,
        "",
        render_body(live),
    )
    .into_string()
}

/// Render the short page for a login the live table does not know.
pub(crate) fn render_offline_page(login: &str, session: Option<&SessionView>) -> String {
    layout(
        &format!("{login} — Twitch"),
        session,
        "",
        render_offline(login),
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
