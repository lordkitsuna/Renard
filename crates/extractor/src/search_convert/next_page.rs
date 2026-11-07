use model::music_search::MusicSearchKind;
use rustypipe::model::paginator::{ContinuationEndpoint, Paginator};
use rustypipe::param::search_filter::ItemType;
use serde::Deserialize;
use serde::Serialize;

use crate::extract_error::ExtractError;

/// Encodes the continuation of a search page as a next-page token, using
/// `fallback_visitor_data` when the paginator carries no visitor data of its
/// own.
///
/// Returns `None` when there is no continuation token.
pub fn encode_next<T>(
    paginator: &Paginator<T>,
    item_type: Option<ItemTypeToken>,
    fallback_visitor_data: Option<&str>,
) -> Option<String> {
    let ctoken = paginator.ctoken.clone()?;
    let next = NextPage {
        ctoken,
        endpoint: paginator.endpoint,
        visitor_data: paginator
            .visitor_data
            .clone()
            .or_else(|| fallback_visitor_data.map(str::to_owned)),
        item_type,
    };
    Some(serde_json::to_string(&next).expect("NextPage serializes to JSON"))
}

/// Decodes a next-page token produced by [`encode_next`].
///
/// A music next-page token (see [`encode_music_next`]) is rejected with
/// [`ExtractError::BadNextPage`].
pub fn decode_next(nextpage: &str) -> Result<NextPage, ExtractError> {
    serde_json::from_str(nextpage).map_err(|_| ExtractError::BadNextPage)
}

/// Encodes the continuation of a music search page as a next-page token,
/// carrying `kind` so the next page keeps the same filter.
pub fn encode_music_next(
    kind: MusicSearchKind,
    ctoken: &str,
    visitor_data: Option<&str>,
) -> String {
    let next = MusicNextPage {
        kind: kind.as_filter().to_owned(),
        ctoken: ctoken.to_owned(),
        visitor_data: visitor_data.map(str::to_owned),
    };
    serde_json::to_string(&next).expect("MusicNextPage serializes to JSON")
}

/// Decodes a music next-page token produced by [`encode_music_next`].
///
/// Returns the kind, ctoken and visitor data; an unknown kind or a garbled
/// token yields [`ExtractError::BadNextPage`].
pub fn decode_music_next(
    nextpage: &str,
) -> Result<(MusicSearchKind, String, Option<String>), ExtractError> {
    let next: MusicNextPage =
        serde_json::from_str(nextpage).map_err(|_| ExtractError::BadNextPage)?;
    let kind = MusicSearchKind::from_filter(&next.kind).ok_or(ExtractError::BadNextPage)?;
    Ok((kind, next.ctoken, next.visitor_data))
}

/// A music search continuation token handed back to the client.
#[derive(Debug, Serialize, Deserialize)]
pub struct MusicNextPage {
    /// The music search kind filter string, so the next page keeps the kind.
    pub kind: String,
    /// The continuation token to pass back to YouTube.
    pub ctoken: String,
    /// Visitor data to pass back to YouTube, if any.
    pub visitor_data: Option<String>,
}

#[cfg(test)]
#[path = "next_page_tests.rs"]
mod tests;

/// A search continuation token handed back to the client.
#[derive(Debug, Serialize, Deserialize)]
pub struct NextPage {
    /// The continuation token to pass back to YouTube.
    pub ctoken: String,
    /// The continuation endpoint to resume on.
    pub endpoint: ContinuationEndpoint,
    /// Visitor data to pass back to YouTube, if any.
    pub visitor_data: Option<String>,
    /// The requested item type, so the next page keeps the same filter.
    #[serde(default)]
    pub item_type: Option<ItemTypeToken>,
}

/// The item type inside a next-page token (rustypipe's `ItemType` is not
/// serde-compatible).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ItemTypeToken {
    /// Only videos.
    Video,
    /// Only channels.
    Channel,
    /// Only playlists.
    Playlist,
}

impl ItemTypeToken {
    /// The token for a rustypipe item type.
    pub fn from_item_type(item_type: ItemType) -> Self {
        match item_type {
            ItemType::Video => Self::Video,
            ItemType::Channel => Self::Channel,
            ItemType::Playlist => Self::Playlist,
        }
    }

    /// The rustypipe item type this token encodes.
    pub fn to_item_type(self) -> ItemType {
        match self {
            Self::Video => ItemType::Video,
            Self::Channel => ItemType::Channel,
            Self::Playlist => ItemType::Playlist,
        }
    }
}
