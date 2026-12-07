//! Piped-compatible user playlist management.

mod base;
mod import;
mod ops;
mod videos;

#[cfg(test)]
mod tests;

pub(crate) use base::{
    MAX_PLAYLIST_VIDEOS, create_playlist, playlist_description, playlist_name, user_playlists,
};
pub(crate) use import::import_playlist;
pub use ops::{
    PlaylistOpError, public_user_playlist, user_owns_playlist, user_playlist_add_video,
    user_playlist_create, user_playlist_delete, user_playlist_edit, user_playlist_list,
    user_playlist_remove_video,
};
pub(crate) use videos::valid_video_ids;
pub(crate) use videos::{
    add_videos, clear_playlist, delete_playlist, remove_video, rename_playlist, set_description,
    snapshot_videos,
};
