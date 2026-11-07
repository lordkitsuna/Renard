//! YouTube Music search filters (Piped `filter=music_*`).

/// The five YouTube Music search filters Piped accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MusicSearchKind {
    Songs,
    Videos,
    Albums,
    Playlists,
    Artists,
}

impl MusicSearchKind {
    /// Maps a Piped `filter` value; `None` for non-music filters.
    pub fn from_filter(filter: &str) -> Option<Self> {
        match filter {
            "music_songs" => Some(Self::Songs),
            "music_videos" => Some(Self::Videos),
            "music_albums" => Some(Self::Albums),
            "music_playlists" => Some(Self::Playlists),
            "music_artists" => Some(Self::Artists),
            _ => None,
        }
    }

    /// The Piped `filter` value for this kind.
    pub fn as_filter(self) -> &'static str {
        match self {
            Self::Songs => "music_songs",
            Self::Videos => "music_videos",
            Self::Albums => "music_albums",
            Self::Playlists => "music_playlists",
            Self::Artists => "music_artists",
        }
    }
}

#[cfg(test)]
#[path = "music_search_tests.rs"]
mod tests;
