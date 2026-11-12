//! The source-agnostic item card of the feed grid.

use maud::{Markup, html};

/// The kind of a stream item, deciding the card's badge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    /// A regular video.
    Video,
    /// A live stream.
    Live,
    /// An archived live stream.
    Vod,
}

/// One item as shown in the feed grid, source-agnostic.
#[derive(Debug, Clone)]
pub struct CardItem {
    /// The kind of the item.
    pub kind: ItemKind,
    /// The title.
    pub title: String,
    /// The destination of the card link.
    pub url: String,
    /// The thumbnail image.
    pub thumbnail: Option<String>,
    /// The name of the channel.
    pub channel_name: Option<String>,
    /// The channel page.
    pub channel_url: Option<String>,
    /// The length in seconds.
    pub duration_secs: Option<u64>,
    /// The view count.
    pub views: Option<u64>,
    /// The preformatted publish date.
    pub published_text: Option<String>,
    /// The current live-viewer count.
    pub live_viewers: Option<u64>,
}

/// The URL for an href attribute: only a same-site path starting with `/`
/// or an absolute `https://` URL; everything else is refused.
pub fn safe_href(url: &str) -> Option<&str> {
    if url.starts_with('/') || url.starts_with("https://") {
        Some(url)
    } else {
        None
    }
}

/// The badge text of a duration in seconds: `M:SS` or `H:MM:SS`.
fn duration_text(secs: u64) -> String {
    let hours = secs / 3600;
    let minutes = secs % 3600 / 60;
    let seconds = secs % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// The short text of a count: `123`, `12.3K`, or `12.3M`.
fn count_text(count: u64) -> String {
    if count >= 1_000_000 {
        format!("{:.1}M", count as f64 / 1_000_000.0)
    } else if count >= 1_000 {
        format!("{:.1}K", count as f64 / 1_000.0)
    } else {
        count.to_string()
    }
}

/// The HTML of one card: a lazy 16:9 thumbnail, the title as a link, and a
/// meta line with the kind badge, the duration or live-viewer count, the
/// channel and the publish date.
pub fn item_card(item: &CardItem) -> Markup {
    let thumb: Option<Markup> = item.thumbnail.as_deref().and_then(safe_href).map(|src| {
        html! {
            div class="card-thumb" {
                img src=(src) alt="" width="640" height="360" loading="lazy" ;
            }
        }
    });
    let title_html: Markup = match safe_href(&item.url) {
        Some(href) => html! {
            a href=(href) { (item.title) }
        },
        None => html! {
            (item.title)
        },
    };
    let badge: Option<Markup> = match item.kind {
        ItemKind::Live => Some(html! {
            span class="badge badge-live" { "LIVE" }
        }),
        ItemKind::Vod => Some(html! {
            span class="badge" { "VOD" }
        }),
        ItemKind::Video => item.duration_secs.map(|secs| {
            html! {
                span class="badge" { (duration_text(secs)) }
            }
        }),
    };
    let live_viewers: Option<Markup> = item.live_viewers.map(|count| {
        html! {
            span class="card-viewers" { (count_text(count)) " watching" }
        }
    });
    let channel: Option<Markup> = item.channel_name.as_deref().map(|name| {
        match item.channel_url.as_deref().and_then(safe_href) {
            Some(href) => html! {
                a class="card-channel" href=(href) { (name) }
            },
            None => html! {
                span class="card-channel" { (name) }
            },
        }
    });
    let views: Option<Markup> = item.views.map(|count| {
        html! {
            span { (count_text(count)) " views" }
        }
    });
    let published: Option<Markup> = item.published_text.as_deref().map(|text| {
        html! {
            span { (text) }
        }
    });
    html! {
        article class="card" {
            @if let Some(thumb) = thumb {
                (thumb)
            }
            div class="card-body" {
                h2 class="card-title" {
                    (title_html)
                }
                div class="card-meta" {
                    @if let Some(badge) = badge {
                        (badge)
                    }
                    @if let Some(live_viewers) = live_viewers {
                        (live_viewers)
                    }
                    @if let Some(channel) = channel {
                        (channel)
                    }
                    @if let Some(published) = published {
                        (published)
                    }
                    @if let Some(views) = views {
                        (views)
                    }
                }
            }
        }
    }
}
