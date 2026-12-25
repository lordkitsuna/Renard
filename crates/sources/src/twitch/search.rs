//! Twitch search (twitch-search-1): the channels and live streams matching
//! a query, from one GQL request with the public web client id.
//!
//! Only the first page exists without a client-integrity token (see
//! [`SEARCH_QUERY`]), and saved broadcasts cannot be searched at all, so a
//! search answers once with up to [`SEARCH_LIMIT`] of each.

use crate::error::SourceError;
use crate::twitch::TwitchSource;
use crate::twitch::gql::{GqlSearchStream, GqlUser, SEARCH_QUERY};
use crate::twitch::parse_utc_z;

/// How many channels and how many live streams one search asks for.
pub const SEARCH_LIMIT: i64 = 40;
/// The longest query sent (Twitch's own box allows about this much).
const MAX_QUERY_CHARS: usize = 100;

/// One matching channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TwitchChannelHit {
    /// The numeric user id.
    pub id: String,
    /// The login (the channel page's name).
    pub login: String,
    /// The display name.
    pub name: String,
    /// The avatar URL (Twitch's CDN).
    pub avatar_url: Option<String>,
    /// The follower count, when Twitch gives one.
    pub followers: Option<i64>,
    /// Whether the channel is live right now.
    pub live: bool,
}

/// One matching live stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TwitchStreamHit {
    /// The broadcaster's login.
    pub login: String,
    /// The broadcaster's display name.
    pub name: String,
    /// The stream title.
    pub title: String,
    /// The current viewer count.
    pub viewers: Option<i64>,
    /// The preview image (640x360, Twitch's CDN).
    pub preview_url: Option<String>,
    /// The category.
    pub game: Option<String>,
    /// When the stream started, epoch milliseconds.
    pub started_ms: Option<i64>,
}

/// The answer of one search.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TwitchSearch {
    /// Matching channels, Twitch's order.
    pub channels: Vec<TwitchChannelHit>,
    /// Matching live streams, Twitch's order.
    pub streams: Vec<TwitchStreamHit>,
}

impl TwitchSource {
    /// The channels and live streams matching `query`. An empty query asks
    /// nothing and finds nothing.
    ///
    /// # Errors
    /// [`SourceError::Throttled`] on 429, [`SourceError::Other`] for any
    /// other failure.
    pub async fn search(&self, query: &str) -> Result<TwitchSearch, SourceError> {
        let query: String = query.trim().chars().take(MAX_QUERY_CHARS).collect();
        if query.is_empty() {
            return Ok(TwitchSearch::default());
        }
        let parsed = self
            .gql(
                "Search",
                serde_json::json!({ "query": query, "first": SEARCH_LIMIT }),
                Some(SEARCH_QUERY),
                None,
            )
            .await?;
        let Some(data) = parsed.data else {
            return Ok(TwitchSearch::default());
        };
        let channels = data
            .search_users
            .map(|found| found.edges)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|edge| edge.node)
            .filter_map(channel_hit)
            .collect();
        let streams = data
            .search_streams
            .map(|found| found.edges)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|edge| edge.node)
            .filter_map(stream_hit)
            .collect();
        Ok(TwitchSearch { channels, streams })
    }
}

/// A login Twitch could have issued: ASCII letters, digits and `_`.
fn plain_login(login: &str) -> bool {
    !login.is_empty()
        && login.len() <= 25
        && login
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// A non-empty text field.
fn present(text: Option<String>) -> Option<String> {
    text.filter(|text| !text.trim().is_empty())
}

pub(crate) fn channel_hit(user: GqlUser) -> Option<TwitchChannelHit> {
    let login = user.login.filter(|login| plain_login(login))?;
    Some(TwitchChannelHit {
        id: user.id,
        name: present(user.display_name).unwrap_or_else(|| login.clone()),
        login,
        avatar_url: present(user.profile_image_url),
        followers: user.followers.and_then(|count| count.total_count),
        live: user.stream.is_some(),
    })
}

pub(crate) fn stream_hit(stream: GqlSearchStream) -> Option<TwitchStreamHit> {
    let broadcaster = stream.broadcaster?;
    let login = broadcaster.login.filter(|login| plain_login(login))?;
    Some(TwitchStreamHit {
        name: present(broadcaster.display_name).unwrap_or_else(|| login.clone()),
        login,
        title: present(stream.title).unwrap_or_default(),
        viewers: stream.viewers_count,
        preview_url: present(stream.preview_image_url),
        game: stream.game.and_then(|game| present(game.display_name)),
        started_ms: stream.created_at.as_deref().and_then(parse_utc_z),
    })
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
