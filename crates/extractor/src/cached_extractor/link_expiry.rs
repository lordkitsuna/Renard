//! Whether a cached `/streams` answer can still play (fix-stream-age).
//!
//! YouTube's media links carry their own death time (`expire=`, epoch
//! seconds, about 6 h after the fetch). The caches above the extractor can
//! hold an answer longer than that: a database row is loaded up to the
//! fresh TTL old and then kept in memory for a full TTL more, and the
//! database fallback serves rows up to a week old. An answer whose links
//! are dead (or about to die) is fetched again instead of served.

use model::streams::Streams;

/// How long a link must still live to be served: time to start playing
/// and buffer.
pub(super) const LINK_MARGIN_SECS: u64 = 10 * 60;

/// The `expire` query value of one media URL, if it has one.
fn expire_param(url: &str) -> Option<u64> {
    let (_, query) = url.split_once('?')?;
    query
        .split(['&', '#'])
        .find_map(|pair| pair.strip_prefix("expire="))
        .and_then(|value| value.parse().ok())
}

/// When the first of the answer's media links dies, in epoch seconds;
/// `None` when no link names it (no media links, or a form without the
/// query value, such as a live HLS manifest).
pub(super) fn links_expire_at(streams: &Streams) -> Option<u64> {
    let urls = streams
        .video_streams
        .iter()
        .chain(&streams.audio_streams)
        .filter_map(|stream| stream.url.as_deref())
        .chain(streams.hls.as_deref())
        .chain(streams.dash.as_deref());
    urls.filter_map(expire_param).min()
}

/// Whether the answer's links live at least [`LINK_MARGIN_SECS`] past
/// `now_secs`; an answer whose links name no expiry counts as alive.
pub(super) fn links_alive(streams: &Streams, now_secs: u64) -> bool {
    links_expire_at(streams).is_none_or(|expire| expire > now_secs + LINK_MARGIN_SECS)
}

/// The current time in epoch seconds.
pub(super) fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
#[path = "link_expiry_tests.rs"]
mod link_expiry_tests;
