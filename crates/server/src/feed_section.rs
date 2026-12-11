//! The `[feed]` section of the server config (lib-2).

/// Feed settings: the optional background playability check.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FeedSection {
    /// Fetch each newly discovered YouTube video once in the background
    /// so `/x/feed` knows its `membersOnly` / `ageRestricted` flags (and its
    /// streams are cached). Off by default: it adds one player request per
    /// new video.
    pub check_new_items: bool,
    /// The most background checks per hour.
    pub check_rate_per_hour: u32,
}

impl Default for FeedSection {
    fn default() -> Self {
        Self {
            check_new_items: false,
            check_rate_per_hour: 120,
        }
    }
}
