//! The opt-in filters of the feed page: "hide watched" drops the videos of
//! the user's watch history, and "new since last visit" keeps only the
//! uploads strictly newer than a timestamp. Both are off by default, so a
//! request without the params behaves exactly as before.

use std::collections::{HashMap, HashSet};

use maud::{Markup, html};
use model::StreamItem;
use model::video_id::VideoId;

/// Which service's items the feed shows (twitch-feed-1): both by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FeedSource {
    /// YouTube and Twitch together.
    #[default]
    All,
    /// YouTube only.
    YouTube,
    /// Twitch only.
    Twitch,
}

impl FeedSource {
    /// The `source` parameter value; none for [`FeedSource::All`].
    pub fn param(self) -> Option<&'static str> {
        match self {
            FeedSource::All => None,
            FeedSource::YouTube => Some("youtube"),
            FeedSource::Twitch => Some("twitch"),
        }
    }

    /// Whether YouTube items are shown.
    pub fn youtube(self) -> bool {
        self != FeedSource::Twitch
    }

    /// Whether Twitch items are shown.
    pub fn twitch(self) -> bool {
        self != FeedSource::YouTube
    }
}

/// The `source` parameter: `youtube` or `twitch`; anything else is both.
pub fn source_requested(query: &HashMap<String, String>) -> FeedSource {
    match query.get("source").map(String::as_str) {
        Some("youtube") => FeedSource::YouTube,
        Some("twitch") => FeedSource::Twitch,
        _ => FeedSource::All,
    }
}

/// The resolved feed filters of a request: the watched set to drop and the
/// "newer than this" upload threshold, in unix seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FeedFilters {
    /// Drop the videos of the user's watch history.
    pub hide_watched: bool,
    /// Keep only uploads strictly newer than this unix-seconds timestamp.
    pub since: Option<i64>,
    /// Keep only the channels of this subscription group of the user.
    pub subscription_group: Option<uuid::Uuid>,
    /// Keep only this service's items.
    pub source: FeedSource,
    /// The user's feed preferences differ from the plain defaults (prefs-2),
    /// so a bare `/ui/feed` redirects to their preferred view: a link to the
    /// plain newest-first view must then say `group=newest` explicitly. Not
    /// a filter; off for everyone on the defaults, whose URLs are unchanged.
    pub pin_view: bool,
}

impl FeedFilters {
    /// Whether any filter is active.
    pub fn is_active(&self) -> bool {
        self.hide_watched
            || self.since.is_some()
            || self.subscription_group.is_some()
            || self.source != FeedSource::All
    }
}

/// The two forms of the `since` parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SinceRequest {
    /// Use the user's last feed visit as the threshold.
    Last,
    /// Use this unix-seconds timestamp as the threshold.
    Seconds(i64),
}

/// The `sgroup` parameter: a subscription group id, when it parses.
pub fn subscription_group_requested(query: &HashMap<String, String>) -> Option<uuid::Uuid> {
    query
        .get("sgroup")
        .and_then(|value| uuid::Uuid::parse_str(value).ok())
}

/// The `hide_watched` flag: on for `hide_watched=1` only.
pub fn hide_watched_requested(query: &HashMap<String, String>) -> bool {
    query.get("hide_watched").is_some_and(|value| value == "1")
}

/// The `since` parameter, if present and usable: `last` asks for the user's
/// last feed visit, a digit string is a unix-seconds threshold; anything
/// else is ignored.
pub fn since_requested(query: &HashMap<String, String>) -> Option<SinceRequest> {
    let raw = query.get("since")?;
    if raw == "last" {
        return Some(SinceRequest::Last);
    }
    let seconds = parse_since(raw)?;
    Some(SinceRequest::Seconds(seconds))
}

/// A unix-seconds threshold from a digit string, `0..=u32::MAX`; `None` for
/// anything that is not plain digits within that range.
pub fn parse_since(raw: &str) -> Option<i64> {
    if raw.is_empty() || !raw.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let value = raw.parse::<i64>().ok()?;
    (0..=i64::from(u32::MAX)).contains(&value).then_some(value)
}

/// The video id of a feed item: the `v` parameter of its `/watch?v=<id>`
/// url, validated; `None` when the url has no valid id.
pub fn item_video_id(item: &StreamItem) -> Option<String> {
    let url = item.url.as_deref()?;
    let after = url.strip_prefix("/watch?v=")?;
    let id = after.split('&').next()?;
    Some(VideoId::try_new(id).ok()?.as_str().to_string())
}

/// The items minus the user's watched videos; items without a resolvable
/// video id are kept.
pub fn hide_watched(items: Vec<StreamItem>, watched: &HashSet<String>) -> Vec<StreamItem> {
    items
        .into_iter()
        .filter(|item| item_video_id(item).is_none_or(|id| !watched.contains(&id)))
        .collect()
}

/// The items uploaded strictly after `since` (unix seconds): an upload at
/// exactly the threshold is not new, and items without a known upload time
/// are dropped.
pub fn since_newer(items: Vec<StreamItem>, since: i64) -> Vec<StreamItem> {
    let threshold_ms = since * 1000;
    items
        .into_iter()
        .filter(|item| item.uploaded > threshold_ms)
        .collect()
}

/// The items that pass the active filters, in the given order.
pub fn apply_filters(
    items: Vec<StreamItem>,
    filters: &FeedFilters,
    watched: &HashSet<String>,
) -> Vec<StreamItem> {
    let mut items = items;
    if filters.hide_watched {
        items = hide_watched(items, watched);
    }
    if let Some(since) = filters.since {
        items = since_newer(items, since);
    }
    items
}

/// The feed page query string of `group` + `filters` with the active params
/// only, or the empty string; every value passed here is already validated.
pub fn feed_query(group: bool, filters: &FeedFilters) -> String {
    let mut parts: Vec<String> = Vec::new();
    if group {
        parts.push("group=channel".to_string());
    }
    if filters.hide_watched {
        parts.push("hide_watched=1".to_string());
    }
    if let Some(since) = filters.since {
        parts.push(format!("since={since}"));
    }
    if let Some(group) = filters.subscription_group {
        parts.push(format!("sgroup={group}"));
    }
    if let Some(source) = filters.source.param() {
        parts.push(format!("source={source}"));
    }
    if parts.is_empty() && filters.pin_view {
        parts.push("group=newest".to_string());
    }
    if parts.is_empty() {
        return String::new();
    }
    format!("?{}", parts.join("&"))
}

/// The feed page url with the given view options.
pub fn feed_url(group: bool, filters: &FeedFilters) -> String {
    format!("/ui/feed{}", feed_query(group, filters))
}

/// The feed page url that switches on the "new since last visit" filter and
/// keeps the other view options.
#[cfg(test)]
pub fn feed_url_last_visit(group: bool, hide_watched: bool) -> String {
    feed_url_last_visit_in(group, hide_watched, None)
}

/// [`feed_url_last_visit`] within a subscription group.
#[cfg(test)]
pub fn feed_url_last_visit_in(
    group: bool,
    hide_watched: bool,
    subscription_group: Option<uuid::Uuid>,
) -> String {
    feed_url_last_visit_with(
        group,
        &FeedFilters {
            hide_watched,
            subscription_group,
            ..FeedFilters::default()
        },
    )
}

/// [`feed_url_last_visit`] keeping `filters`' group and source.
pub fn feed_url_last_visit_with(group: bool, filters: &FeedFilters) -> String {
    let base = feed_query(
        group,
        &FeedFilters {
            since: None,
            pin_view: false,
            ..*filters
        },
    );
    if base.is_empty() {
        return "/ui/feed?since=last".to_string();
    }
    format!("/ui/feed{base}&since=last")
}

/// The load-more control of the next feed page; the active filter params
/// carry into the link so the paging stays filtered.
pub fn load_more(offset: usize, filters: &FeedFilters) -> Markup {
    let query = feed_query(false, filters);
    let url = if query.is_empty() {
        format!("/ui/feed/more?offset={offset}")
    } else {
        format!("/ui/feed/more?offset={offset}&{}", &query[1..])
    };
    html! {
        button hx-get=(url) hx-target="this" hx-swap="outerHTML" type="button" class="load-more" {
            "Load more"
        }
    }
}

/// The All / YouTube / Twitch choice (twitch-feed-1), keeping the other
/// view options.
pub fn source_toggle(group: bool, filters: &FeedFilters) -> Markup {
    let choices: Vec<(bool, String, &str)> = [
        (FeedSource::All, "All"),
        (FeedSource::YouTube, "YouTube"),
        (FeedSource::Twitch, "Twitch"),
    ]
    .into_iter()
    .map(|(source, label)| {
        let url = feed_url(group, &FeedFilters { source, ..*filters });
        (source == filters.source, url, label)
    })
    .collect();
    html! {
        div class="feed-toggle feed-source" role="group" aria-label="Show" {
            @for (active, url, label) in choices {
                @if active {
                    a class="active" href=(url) aria-current="true" { (label) }
                } @else {
                    a href=(url) { (label) }
                }
            }
        }
    }
}

/// The toggle pair between the flat and the grouped view, for the unfiltered
/// feed where no filter toolbar is shown.
fn toggle_pair(group: bool, filters: &FeedFilters) -> Markup {
    let newest = feed_url(false, filters);
    html! {
        div class="feed-toggle" {
            @if group {
                a href=(newest) { "Newest first" }
                a class="active" href="/ui/feed?group=channel" { "Group by channel" }
            } @else {
                a class="active" href=(newest) { "Newest first" }
                a href="/ui/feed?group=channel" { "Group by channel" }
            }
        }
    }
}

/// The header of the feed body: the filter toolbar when any filter is
/// active (or the plain toggle pair), and the notice lines for the "new
/// since last visit" filter.
pub fn feed_header(group: bool, filters: &FeedFilters, no_previous_visit: bool) -> Markup {
    html! {
        (source_toggle(group, filters))
        @if filters.is_active() {
            (filter_toolbar(group, filters))
        } @else {
            (toggle_pair(group, filters))
        }
        @if filters.since.is_some() {
            (since_notice(filters.since.expect("the guard above is_some")))
        }
        @if no_previous_visit {
            p class="feed-notice" { "No previous visit recorded yet." }
        }
        // decisions-e: the RSS link carries a feed token, made on the
        // settings page (the session token never goes into a feed URL).
        p class="feed-rss-link" { a href="/ui/settings#feed-rss" { "RSS feed link" } }
    }
}

/// The filter toolbar: the group toggle plus the "hide watched" and "new
/// since last visit" toggles, all plain links that keep the other params.
pub fn filter_toolbar(group: bool, filters: &FeedFilters) -> Markup {
    let current = feed_url(group, filters);
    let without_group = feed_url(false, filters);
    let with_group = feed_url(true, filters);
    let show_watched = feed_url(
        group,
        &FeedFilters {
            hide_watched: false,
            ..*filters
        },
    );
    let hide_watched_url = feed_url(
        group,
        &FeedFilters {
            hide_watched: true,
            ..*filters
        },
    );
    let all_videos = feed_url(
        group,
        &FeedFilters {
            since: None,
            ..*filters
        },
    );
    let since_last = feed_url_last_visit_with(group, filters);
    html! {
        div class="feed-toolbar" {
            div class="feed-toggle" {
                @if group {
                    a href=(without_group) { "Newest first" }
                    a class="active" href=(with_group) { "Group by channel" }
                } @else {
                    a class="active" href=(without_group) { "Newest first" }
                    a href=(with_group) { "Group by channel" }
                }
            }
            div class="feed-toggle" {
                @if filters.hide_watched {
                    a href=(show_watched) { "Show watched" }
                    a class="active" href=(current) { "Hide watched" }
                } @else {
                    a href=(hide_watched_url) { "Hide watched" }
                    a class="active" href=(current) { "Show watched" }
                }
            }
            div class="feed-toggle" {
                @if filters.since.is_some() {
                    a href=(all_videos) { "All videos" }
                    a class="active" href=(current) { "New since last visit" }
                } @else {
                    a class="active" href=(current) { "All videos" }
                    a href=(since_last) { "New since last visit" }
                }
            }
        }
    }
}

/// The notice shown above the list while the "new since last visit" filter
/// is active.
pub fn since_notice(since: i64) -> Markup {
    let text = format_utc_minutes(since);
    html! {
        p class="feed-notice" { ("New since your last visit (") (text) ")"}
    }
}

/// The days, month and day (1-12) and day (1-31) of the UTC date of the
/// unix-seconds timestamp, counted from 1970-01-01.
fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y } as i32, m, d)
}

/// The unix-seconds timestamp as a UTC `YYYY-MM-DD HH:MM UTC` string.
pub fn format_utc_minutes(secs: i64) -> String {
    let (year, month, day) = civil_from_days(secs.div_euclid(86_400));
    let rem = secs.rem_euclid(86_400);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        rem / 3600,
        rem % 3600 / 60
    )
}
