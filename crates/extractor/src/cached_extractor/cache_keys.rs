use std::cmp::Eq;
use std::hash::Hash;

/// Key of the `search` cache: the query plus the filter's `as_str`.
#[derive(Hash, PartialEq, Eq, Clone)]
pub(super) struct SearchKey {
    /// The search query.
    pub(super) query: String,
    /// `SearchFilter::as_str` of the filter.
    pub(super) filter: &'static str,
}

/// Key of the `channel_next`, `playlist_next` and `comments_next` caches:
/// the id plus the nextpage token.
#[derive(Hash, PartialEq, Eq, Clone)]
pub(super) struct ChannelNextKey {
    /// The channel, playlist or video id.
    pub(super) id: String,
    /// The nextpage token.
    pub(super) nextpage: String,
}

/// Key of the `channel_tab` cache: the tab data plus the optional nextpage.
#[derive(Hash, PartialEq, Eq, Clone)]
pub(super) struct ChannelTabKey {
    /// The tab data.
    pub(super) data: String,
    /// The nextpage token, if any.
    pub(super) nextpage: Option<String>,
}
