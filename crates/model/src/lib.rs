//! API JSON types (serde) for the Piped-compatible public API.
//!
//! One module per endpoint family (streams, channels, search, playlists,
//! comments, auth). Shapes follow the OpenAPI contract in PLAN.md
//! ("Inventory: API"). Pure data: no I/O here.

mod serde_support;

pub use serde_support::in_cache_form;

pub mod channel;
pub mod chat;
pub mod comments;
pub mod credentials;
pub mod music_search;
pub mod playlist;
pub mod search;
pub mod source;
pub mod streams;
pub mod video_id;

pub use channel::{Channel, ChannelTab, ChannelTabPage, StreamsPage};
pub use chat::{
    ChatBadge, ChatClearance, ChatEmote, ChatEvent, ChatMessage, ChatNotice, ChatNoticeKind,
    ChatRoomState,
};
pub use comments::{Comment, CommentsPage};
pub use playlist::Playlist;
pub use search::{
    ChannelItem, ContentItem, InvalidSearchFilter, PlaylistItem, SearchFilter, SearchResult,
};
pub use source::{ChannelRef, Item, ItemKind, LiveStatus, Playback, PlaybackFormat, Service};
pub use streams::{
    ChapterSegment, MetaInfo, PipedStream, PoToken, PreviewFrames, StreamItem, Streams, Subtitle,
};
pub use video_id::{InvalidVideoId, VideoId};
