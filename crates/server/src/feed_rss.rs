//! Fetch and parse YouTube channel Atom feeds (RSS) for feed refresh.
//!
//! The parsed entries are only a cheap change detector: the refresher
//! later compares the video ids against the stored ones, and full items
//! always come from the extractor.

use std::collections::HashSet;
use std::time::Duration;

use time::format_description::well_known::Rfc3339;

/// Base URL of YouTube's channel Atom feed endpoint.
pub const RSS_BASE_URL: &str = "https://www.youtube.com/feeds/videos.xml";
/// Client-side deadline for the whole feed request, in seconds.
pub const RSS_TIMEOUT_SECS: u64 = 10;
/// Hard cap on the feed body size, in bytes.
pub const RSS_MAX_BYTES: usize = 2_000_000;

/// Maximum number of entries returned by [`parse_channel_feed`].
const MAX_ENTRIES: usize = 100;

/// One video entry from a channel Atom feed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RssEntry {
    /// The YouTube video id (`yt:videoId`).
    pub video_id: String,
    /// The entry title, or the empty string if the feed has none.
    pub title: String,
    /// Publication time in epoch milliseconds; 0 if absent or unparseable.
    pub published_ms: i64,
}

/// Failure of an RSS feed fetch or parse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RssError {
    /// The server answered with a non-2xx status.
    Http(u16),
    /// The connection or the transfer failed.
    Network,
    /// The whole request took longer than `RSS_TIMEOUT_SECS` seconds.
    Timeout,
    /// The body exceeds `RSS_MAX_BYTES`.
    TooLarge,
    /// The document is not well-formed XML, is not UTF-8, or the URL is invalid.
    Malformed,
}

/// Parse a channel Atom feed into entries, in feed order.
///
/// Every `entry` element of the document is an entry; entries without a
/// valid video id are skipped, duplicates keep the first, and at most
/// [`MAX_ENTRIES`] entries are returned.
pub fn parse_channel_feed(xml: &str) -> Result<Vec<RssEntry>, RssError> {
    let document = roxmltree::Document::parse(xml).map_err(|_| RssError::Malformed)?;
    let mut entries: Vec<RssEntry> = Vec::new();
    let mut seen_ids: HashSet<String> = HashSet::new();
    for entry in document
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == "entry")
    {
        let Some(id) = child_text(entry, "videoId") else {
            continue;
        };
        let id = id.trim().to_string();
        if is_valid_video_id(&id) && seen_ids.insert(id.clone()) {
            let title = child_text(entry, "title").unwrap_or_default();
            let published_ms =
                child_text(entry, "published").map_or(0, |text| parse_rfc3339_ms(&text));
            entries.push(RssEntry {
                video_id: id,
                title,
                published_ms,
            });
            if entries.len() >= MAX_ENTRIES {
                break;
            }
        }
    }
    Ok(entries)
}

/// Build the feed URL for a channel, or None if the id is not a valid
/// video id (which also rules out URL and query injection).
pub fn feed_url(base: &str, channel_id: &str) -> Option<String> {
    if is_valid_video_id(channel_id) {
        Some(format!("{base}?channel_id={channel_id}"))
    } else {
        None
    }
}

/// Fetch and parse the Atom feed of a channel.
///
/// `client` owns the User-Agent and redirect policy; production callers
/// pass `RSS_BASE_URL`.
pub async fn fetch_channel_feed(
    client: &reqwest::Client,
    base: &str,
    channel_id: &str,
) -> Result<Vec<RssEntry>, RssError> {
    let url = feed_url(base, channel_id).ok_or(RssError::Malformed)?;
    let body = tokio::time::timeout(Duration::from_secs(RSS_TIMEOUT_SECS), async {
        let mut response = client
            .get(&url)
            .send()
            .await
            .map_err(|_| RssError::Network)?;
        let status = response.status();
        if !status.is_success() {
            return Err(RssError::Http(status.as_u16()));
        }
        let too_large = response
            .content_length()
            .is_some_and(|length| length > RSS_MAX_BYTES as u64);
        if too_large {
            return Err(RssError::TooLarge);
        }
        let mut body: Vec<u8> = Vec::new();
        loop {
            let chunk = response.chunk().await.map_err(|_| RssError::Network)?;
            let Some(chunk) = chunk else {
                break;
            };
            body.extend_from_slice(&chunk);
            if body.len() > RSS_MAX_BYTES {
                return Err(RssError::TooLarge);
            }
        }
        Ok::<Vec<u8>, RssError>(body)
    })
    .await
    .map_err(|_| RssError::Timeout)?;
    let body = body?;
    let xml = String::from_utf8(body).map_err(|_| RssError::Malformed)?;
    parse_channel_feed(&xml)
}

/// The text of the first child of `element` with the given local name,
/// or None.
fn child_text(element: roxmltree::Node, local_name: &str) -> Option<String> {
    element.children().find_map(|child| {
        if child.is_element() && child.tag_name().name() == local_name {
            child.text().map(str::to_string)
        } else {
            None
        }
    })
}

/// Whether `id` looks like a YouTube video id.
fn is_valid_video_id(id: &str) -> bool {
    (1..=64).contains(&id.chars().count())
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// `text` as epoch milliseconds, or 0 when unparseable.
fn parse_rfc3339_ms(text: &str) -> i64 {
    let moment = match time::OffsetDateTime::parse(text.trim(), &Rfc3339) {
        Ok(moment) => moment,
        Err(_) => return 0,
    };
    moment.unix_timestamp() * 1000 + moment.millisecond() as i64
}
