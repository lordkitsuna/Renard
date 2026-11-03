//! API JSON types (serde) for the Piped-compatible public API.
//!
//! One module per endpoint family (streams, channels, search, playlists,
//! comments, auth). Shapes follow the OpenAPI contract in PLAN.md
//! ("Inventory: API"). Pure data: no I/O here.

pub mod search;
pub mod streams;
pub mod video_id;

pub use search::{
    ChannelItem, ContentItem, InvalidSearchFilter, PlaylistItem, SearchFilter, SearchResult,
};
pub use streams::{
    ChapterSegment, MetaInfo, PipedStream, PreviewFrames, StreamItem, Streams, Subtitle,
};
pub use video_id::{InvalidVideoId, VideoId};
