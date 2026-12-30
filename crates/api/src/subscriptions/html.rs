//! Plain wrappers for the HTML layer: no axum extraction, no db types in the
//! return values.

use uuid::Uuid;

use crate::api_error::ApiError;
use crate::subscriptions::types::SERVICE;

/// One row of an account's subscriptions: the channel id with the lazily
/// resolved metadata snapshot (a missing name falls back to the id).
#[derive(Debug, Clone)]
pub struct SubscriptionRow {
    pub channel_id: String,
    /// Which service the row belongs to: `"youtube"` or `"twitch"`.
    pub service: String,
    pub name: String,
    pub avatar_url: Option<String>,
    pub verified: bool,
    /// The Twitch login of a Twitch row; `None` for YouTube rows.
    pub handle: Option<String>,
    /// Whether the channel has been gone on enough refresh rounds to be
    /// shown as unavailable.
    pub gone: bool,
    /// Whether a Twitch row's channel is live right now; `false` for YouTube
    /// rows.
    pub live: bool,
}

/// The account's subscriptions: YouTube rows with their stored metadata
/// (nothing is fetched here; the `/subscriptions` route resolves and stores
/// missing names), and Twitch follows.
pub async fn list_user_subscriptions(
    db: &db::Db,
    user_id: Uuid,
) -> Result<Vec<SubscriptionRow>, ApiError> {
    let rows = db
        .list_subscriptions(user_id, SERVICE)
        .await
        .map_err(|_| ApiError::unavailable("subscription lookup failed").user_facing())?;
    let twitch = db
        .list_subscriptions(user_id, "twitch")
        .await
        .map_err(|_| ApiError::unavailable("subscription lookup failed").user_facing())?;
    let ids: Vec<String> = rows.iter().map(|row| row.channel_id.clone()).collect();
    // The background-refreshed channel display data (lib-3) fills avatars
    // the subscription rows lack: every Twitch row, and YouTube rows never
    // resolved. Best-effort: a failed lookup leaves the avatars out.
    let youtube_meta = db.channel_meta(SERVICE, &ids).await.unwrap_or_default();
    let gone = db
        .gone_channel_ids(&ids)
        .await
        .map_err(|_| ApiError::unavailable("subscription lookup failed").user_facing())?;
    let mut out: Vec<SubscriptionRow> = rows
        .into_iter()
        .map(|row| {
            let name = row.name.unwrap_or_else(|| row.channel_id.clone());
            let avatar_url = row.avatar_url.or_else(|| {
                youtube_meta
                    .get(&row.channel_id)
                    .and_then(|meta| meta.avatar_url.clone())
            });
            SubscriptionRow {
                gone: gone.contains(&row.channel_id),
                channel_id: row.channel_id,
                service: SERVICE.to_string(),
                name,
                avatar_url,
                verified: row.verified,
                handle: None,
                live: false,
            }
        })
        .collect();
    let twitch_channel_ids: Vec<String> = twitch.iter().map(|row| row.channel_id.clone()).collect();
    let twitch_meta = db
        .channel_meta("twitch", &twitch_channel_ids)
        .await
        .unwrap_or_default();
    let live_channels = db::twitch_live_flags(db.pool(), &twitch_channel_ids)
        .await
        .map_err(|_| ApiError::unavailable("subscription lookup failed").user_facing())?
        .into_iter()
        .map(|row| row.channel_id)
        .collect::<std::collections::HashSet<String>>();
    out.extend(twitch.into_iter().map(|row| {
        let live = live_channels.contains(&row.channel_id);
        let name = row.name.unwrap_or_else(|| row.channel_id.clone());
        let avatar_url = row.avatar_url.or_else(|| {
            twitch_meta
                .get(&row.channel_id)
                .and_then(|meta| meta.avatar_url.clone())
        });
        SubscriptionRow {
            gone: false,
            channel_id: row.channel_id,
            service: "twitch".to_string(),
            avatar_url,
            name,
            verified: false,
            handle: row.handle,
            live,
        }
    }));
    Ok(out)
}

/// Whether the account is subscribed to the channel.
pub async fn is_subscribed(db: &db::Db, user_id: Uuid, channel_id: &str) -> Result<bool, ApiError> {
    db.is_subscribed(user_id, SERVICE, channel_id)
        .await
        .map_err(|_| ApiError::unavailable("subscription lookup failed").user_facing())
}

/// Subscribe the account to the channel; a second call is a no-op.
pub async fn subscribe_user(db: &db::Db, user_id: Uuid, channel_id: &str) -> Result<(), ApiError> {
    db.subscribe(user_id, SERVICE, channel_id)
        .await
        .map_err(|_| ApiError::unavailable("subscription storage failed").user_facing())
}

/// Unsubscribe the account from the channel; a second call is a no-op.
pub async fn unsubscribe_user(
    db: &db::Db,
    user_id: Uuid,
    channel_id: &str,
) -> Result<(), ApiError> {
    db.unsubscribe(user_id, SERVICE, channel_id)
        .await
        .map(|_| ())
        .map_err(|_| ApiError::unavailable("subscription storage failed").user_facing())
}
