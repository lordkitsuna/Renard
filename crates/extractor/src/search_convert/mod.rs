//! Conversion of rustypipe search types into the Piped-Backend model types.
//!
//! Every function is pure: it only copies and rescales values, it never
//! touches the network. Fields that rustypipe cannot provide are left at
//! their "unknown" defaults (`-1`, `None`, empty).

mod items;
mod next_page;
mod results;

#[cfg(test)]
mod tests;

pub use items::{playlist_item_to_content_item, video_item_to_content_item};
pub use next_page::{decode_music_next, decode_next, encode_music_next, encode_next};
pub use results::search_result;
