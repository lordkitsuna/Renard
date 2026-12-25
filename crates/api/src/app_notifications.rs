//! `/x/app/v1/notifications` (api-app-4, A7): what an app should notify the
//! user about, for an app that asks every now and then, and the channels
//! the user chose for it.

use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::Json;
use db::{ChannelNotifications, Db};
use extractor::Extractor;
use model::source::Service;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;

use crate::accounts::{NOT_ENABLED, authenticate};
use crate::api_error::ApiError;
use crate::config::ApiState;
use crate::x_feed::render_items;

/// The most items of one answer.
const MAX_ITEMS: u32 = 50;

/// The most channels of one change.
const MAX_CHANNELS: usize = 1000;

#[derive(Debug, Deserialize)]
pub(crate) struct NewsParams {
    /// `cursor` of the previous answer.
    since: Option<String>,
}

/// What happened since the previous answer.
#[derive(Debug, Serialize)]
pub(crate) struct NewsPage {
    /// In the form of `/x/feed`, newest first.
    items: Vec<Value>,
    /// The next `since`.
    cursor: String,
}

/// The opaque form of a point in time.
fn encode_cursor(at: OffsetDateTime) -> String {
    (at.unix_timestamp_nanos() / 1000).to_string()
}

/// The point in time [`encode_cursor`] wrote, if `raw` is one.
fn decode_cursor(raw: &str) -> Option<OffsetDateTime> {
    let micros = raw.parse::<i64>().ok()?;
    OffsetDateTime::from_unix_timestamp_nanos(i128::from(micros) * 1000).ok()
}

/// `GET /x/app/v1/notifications?since=`.
pub(crate) async fn news<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Query(params): Query<NewsParams>,
) -> Result<Json<NewsPage>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let (user, _source) = authenticate(&state, &headers).await?;
    let database = enabled(&state)?;
    let since = match params.since.as_deref() {
        None => None,
        Some(raw) => {
            Some(decode_cursor(raw).ok_or_else(|| ApiError::invalid_request("invalid since"))?)
        }
    };
    let news = database
        .news(user.id, since, MAX_ITEMS)
        .await
        .map_err(|_| ApiError::service_unavailable("notification query failed"))?;
    Ok(Json(NewsPage {
        items: render_items(&state, database, &news.items).await?,
        cursor: encode_cursor(news.until),
    }))
}

/// What the user wants to hear about a channel.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Channel {
    service: Service,
    channel_id: String,
    uploads: bool,
    live: bool,
}

/// The body of the channel routes.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Channels {
    channels: Vec<Channel>,
}

/// `GET /x/app/v1/notifications/channels`: the channels with something on.
pub(crate) async fn channels<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
) -> Result<Json<Channels>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let (user, _source) = authenticate(&state, &headers).await?;
    chosen(enabled(&state)?, user.id).await
}

/// `PUT /x/app/v1/notifications/channels`: changes the channels named, and
/// answers like the `GET`.
pub(crate) async fn set_channels<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<Channels>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let (user, _source) = authenticate(&state, &headers).await?;
    let database = enabled(&state)?;
    let Channels { channels } = serde_json::from_slice(&body)
        .map_err(|_| ApiError::invalid_request("the body is not a list of channels"))?;
    if channels.len() > MAX_CHANNELS {
        return Err(ApiError::invalid_request("at most 1000 channels"));
    }
    let changes: Vec<ChannelNotifications> = channels
        .into_iter()
        .map(|channel| ChannelNotifications {
            service: service_name(channel.service).to_owned(),
            channel_id: channel.channel_id,
            uploads: channel.uploads,
            live: channel.live,
        })
        .collect();
    database
        .set_notification_channels(user.id, &changes)
        .await
        .map_err(|_| ApiError::service_unavailable("notification storage failed"))?;
    chosen(database, user.id).await
}

/// The stored name of `service`.
fn service_name(service: Service) -> &'static str {
    match service {
        Service::YouTube => "youtube",
        Service::Twitch => "twitch",
    }
}

fn enabled<E>(state: &ApiState<E>) -> Result<&Db, ApiError> {
    let database = state.db.as_ref();
    database.ok_or_else(|| ApiError::not_found(NOT_ENABLED))
}

async fn chosen(database: &Db, user_id: uuid::Uuid) -> Result<Json<Channels>, ApiError> {
    let rows = database
        .notification_channels(user_id)
        .await
        .map_err(|_| ApiError::service_unavailable("notification lookup failed"))?;
    let channels = rows
        .into_iter()
        .map(|row| Channel {
            service: if row.service == service_name(Service::Twitch) {
                Service::Twitch
            } else {
                Service::YouTube
            },
            channel_id: row.channel_id,
            uploads: row.uploads,
            live: row.live,
        })
        .collect();
    Ok(Json(Channels { channels }))
}

#[cfg(test)]
#[path = "app_notifications_tests.rs"]
mod app_notifications_tests;
