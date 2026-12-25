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

/// The kind of a stream card: a live stream only on positive live evidence
/// from the source. An unknown duration is not live evidence and the card
/// renders as a regular video.
pub fn stream_kind(live: bool, duration: i64) -> ItemKind {
    if live {
        ItemKind::Live
    } else if duration < 0 {
        // An unknown duration is not live evidence.
        ItemKind::Video
    } else {
        ItemKind::Video
    }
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

/// The URL for an href attribute: only a same-site path with a single
/// leading `/` not followed by `/` or `\`, or an absolute `https://` URL;
/// everything else (including the protocol-relative `//host`) is refused.
pub fn safe_href(url: &str) -> Option<&str> {
    let same_site =
        url.starts_with('/') && (url.len() == 1 || !matches!(url.as_bytes()[1], b'/' | b'\\'));
    if url.starts_with("https://") || same_site {
        Some(url)
    } else {
        None
    }
}

/// An image URL for an `img src` (owner 12-14): [`safe_href`]'s check,
/// then routed through the instance's image proxy, so pages load images
/// from the instance only. YouTube sends some channel pictures without a
/// scheme (`//host/path`); they are read as https.
pub fn image_src(url: &str) -> Option<String> {
    if url.starts_with("//") {
        return image_src(&format!("https:{url}"));
    }
    safe_href(url).map(api::web_images::proxied_image)
}

/// One channel as shown in the search results, source-agnostic.
#[derive(Debug, Clone)]
pub struct ChannelCard {
    /// The channel name.
    pub name: String,
    /// The avatar image.
    pub avatar: Option<String>,
    /// The subscriber count; -1 when unknown.
    pub subscribers: i64,
    /// The count is Twitch followers, not YouTube subscribers.
    pub followers: bool,
    /// Whether the channel has the verified mark.
    pub verified: bool,
    /// The channel page.
    pub url: Option<String>,
}

/// One playlist as shown in the search results, source-agnostic.
#[derive(Debug, Clone)]
pub struct PlaylistCard {
    /// The playlist title.
    pub title: String,
    /// The thumbnail image.
    pub thumbnail: Option<String>,
    /// The name of the uploader.
    pub uploader: Option<String>,
    /// The number of videos; -1 when unknown.
    pub videos: i64,
    /// The playlist page.
    pub url: Option<String>,
}

/// The HTML of one card: a lazy 16:9 thumbnail, the title as a link, and a
/// meta line with the kind badge, the duration or live-viewer count, the
/// channel and the publish date.
pub fn item_card(item: &CardItem) -> Markup {
    let thumb: Option<Markup> = item.thumbnail.as_deref().and_then(image_src).map(|src| {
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
                span class="badge" { (crate::format::format_duration(secs)) }
            }
        }),
    };
    let live_viewers: Option<Markup> = item.live_viewers.map(|count| {
        html! {
            span class="card-viewers" { (crate::format::format_count(count)) " watching" }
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
            span { (crate::format::format_count(count)) " views" }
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

/// The HTML of one channel card: a round avatar, the name as a link, the
/// subscriber count and the verified mark.
pub fn channel_card(item: &ChannelCard) -> Markup {
    let avatar: Option<Markup> = item.avatar.as_deref().and_then(image_src).map(|src| {
        html! {
            img class="card-avatar" src=(src) alt="" width="80" height="80" loading="lazy" ;
        }
    });
    let name_html: Markup = match item.url.as_deref().and_then(safe_href) {
        Some(href) => html! {
            a href=(href) { (item.name) }
        },
        None => html! {
            (item.name)
        },
    };
    let subscribers: Option<Markup> = (item.subscribers > 0).then(|| {
        html! {
            span class="card-subscribers" {
                (crate::format::format_count(item.subscribers as u64))
                (if item.followers { " followers" } else { " subscribers" })
            }
        }
    });
    let verified: Option<Markup> = (item.verified).then(|| {
        html! {
            span class="card-verified" title="Verified" { "✔" }
        }
    });
    html! {
        article class="card card-channel" {
            @if let Some(avatar) = avatar {
                (avatar)
            }
            div class="card-body" {
                h2 class="card-title" {
                    (name_html)
                    @if let Some(verified) = verified {
                        (verified)
                    }
                }
                @if let Some(subscribers) = subscribers {
                    div class="card-meta" { (subscribers) }
                }
            }
        }
    }
}

/// The HTML of one playlist card: a lazy 16:9 thumbnail, the title as a
/// link, the uploader and the video count.
pub fn playlist_card(item: &PlaylistCard) -> Markup {
    let thumb: Option<Markup> = item.thumbnail.as_deref().and_then(image_src).map(|src| {
        html! {
            div class="card-thumb" {
                img src=(src) alt="" width="640" height="360" loading="lazy" ;
            }
        }
    });
    let title_html: Markup = match item.url.as_deref().and_then(safe_href) {
        Some(href) => html! {
            a href=(href) { (item.title) }
        },
        None => html! {
            (item.title)
        },
    };
    let videos: Option<Markup> = (item.videos > 0).then(|| {
        html! {
            span { (crate::format::format_count_noun(item.videos as u64, "video", "videos")) }
        }
    });
    html! {
        article class="card card-playlist" {
            @if let Some(thumb) = thumb {
                (thumb)
            }
            div class="card-body" {
                h2 class="card-title" {
                    (title_html)
                }
                div class="card-meta" {
                    @if let Some(uploader) = item.uploader.as_deref() {
                        span class="card-channel" { (uploader) }
                    }
                    @if let Some(videos) = videos {
                        (videos)
                    }
                }
            }
        }
    }
}
