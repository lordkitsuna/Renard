//! The LibreTube-compatible sync routes: `/meta` and the `/v1/*` account,
//! subscription and group routes, served at the server root next to the Piped
//! routes and sharing the same account, session and subscription data.

use axum::response::Json;
use serde::Serialize;

mod account;
mod bookmarks;
mod error;
mod groups;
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

/// The `api` section of /meta.
#[derive(Serialize)]
pub(crate) struct MetaApi {
    #[serde(rename = "libretube-sync")]
    libretube_sync: String,
}

/// The `capabilities` section of /meta.
#[derive(Serialize)]
pub(crate) struct MetaCapabilities {
    oidc: bool,
}

/// The GET /meta response.
#[derive(Serialize)]
pub(crate) struct MetaResponse {
    api: MetaApi,
    version: String,
    capabilities: MetaCapabilities,
}

/// Instance metadata for the sync client: no auth, works without a database.
pub(crate) async fn ltsync_meta() -> Json<MetaResponse> {
    Json(MetaResponse {
        api: MetaApi {
            libretube_sync: "1.0.0".to_string(),
        },
        version: env!("CARGO_PKG_VERSION").to_string(),
        capabilities: MetaCapabilities { oidc: false },
    })
}
