//! The LibreTube-compatible sync routes: `/meta` and the `/v1/*` account,
//! subscription and group routes, served at the server root next to the Piped
//! routes and sharing the same account, session and subscription data.

mod account;
mod bookmarks;
mod error;
pub(crate) mod groups;
mod meta;
mod playlists;
mod subscriptions;
mod watch_history;

pub(crate) use account::{ltsync_delete, ltsync_login, ltsync_register};
pub(crate) use bookmarks::{
    ltsync_delete_playlist_bookmark, ltsync_get_playlist_bookmark, ltsync_list_playlist_bookmarks,
    ltsync_upsert_playlist_bookmark,
};
pub(crate) use groups::{
    ltsync_add_group_channel, ltsync_create_group, ltsync_delete_group, ltsync_get_group,
    ltsync_list_groups, ltsync_remove_group_channel, ltsync_rename_group,
};
pub(crate) use meta::ltsync_meta;
pub(crate) use playlists::{
    ltsync_add_playlist_videos, ltsync_create_playlist, ltsync_delete_playlist,
    ltsync_get_playlist, ltsync_list_playlists, ltsync_remove_playlist_video,
    ltsync_update_playlist,
};
pub(crate) use subscriptions::{
    ltsync_get_subscription, ltsync_list_subscriptions, ltsync_rename_subscription,
    ltsync_subscribe, ltsync_unsubscribe, ltsync_upsert_subscription,
};
pub(crate) use watch_history::{
    ltsync_clear_watch_history, ltsync_delete_watch_history, ltsync_get_watch_history,
    ltsync_list_watch_history, ltsync_patch_watch_history, ltsync_put_watch_history,
};
