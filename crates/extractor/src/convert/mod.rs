//! Conversion of rustypipe types into the Piped-Backend model types.
//!
//! Every function is pure: it only copies and rescales values, it never
//! touches the network. Fields that rustypipe cannot provide are left at
//! their "unknown" defaults (`-1`, `None`, empty).

mod dates;
mod details;
mod format;
mod items;
mod piped_streams;
mod xtags;

#[cfg(test)]
mod tests;

pub use details::{apply_details, streams_from_player};
pub use items::stream_item_from_video_item;
pub use piped_streams::best_thumbnail;
