//! `GET /x/app/v1/feed` (api-app-2, A6): the feed newest first, a page at a
//! time, for an app that opens on it. Its `syncCursor` continues on
//! `/x/feed`, which answers in discovery order, so the app then only asks
//! for what was discovered since.

use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::Json;
use db::{FeedBefore, NewestFeedQuery};
use extractor::Extractor;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::accounts::{NOT_ENABLED, authenticate};
use crate::api_error::ApiError;
use crate::config::ApiState;
use crate::group_ops::{GroupOpError, user_group};
use crate::x_feed::{feed_cursor, render_items};

const DEFAULT_LIMIT: u32 = 50;
const MAX_LIMIT: u32 = 100;

/// The query parameters.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AppFeedParams {
    /// The page size, 1 to [`MAX_LIMIT`].
    limit: Option<u32>,
    /// `nextBefore` of the previous page.
    before: Option<String>,
    /// A subscription group's id: only its channels.
    group: Option<Uuid>,
    /// Leave out videos in the user's watch history.
    #[serde(default)]
    hide_watched: bool,
}

/// One page of the feed.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AppFeed {
    /// The items in the form of `/x/feed`.
    items: Vec<Value>,
    /// The `before` of the next page; null on the last one.
    next_before: Option<String>,
    /// The `cursor` for `/x/feed` that returns what is discovered after
    /// this answer; null while the feed is empty.
    sync_cursor: Option<String>,
}

/// The opaque position of an item in the newest-first order.
fn encode_before(item: &db::XFeedItem) -> String {
    format!("{}.{}.{}", item.uploaded_ms, item.service, item.video_id)
}

/// The position [`encode_before`] wrote, if `raw` is one.
fn decode_before(raw: &str) -> Option<FeedBefore> {
    let mut parts = raw.splitn(3, '.');
    let uploaded_ms = parts.next()?.parse::<i64>().ok()?;
    let service = parts.next().filter(|part| !part.is_empty())?;
    let video_id = parts.next().filter(|part| !part.is_empty())?;
    Some(FeedBefore {
        uploaded_ms,
        service: service.to_owned(),
        video_id: video_id.to_owned(),
    })
}

/// `GET /x/app/v1/feed`.
pub(crate) async fn app_feed<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Query(params): Query<AppFeedParams>,
) -> Result<Json<AppFeed>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let (user, _source) = authenticate(&state, &headers).await?;
    let database = state
        .db
        .as_ref()
        .ok_or_else(|| ApiError::not_found(NOT_ENABLED))?;
    let limit = params.limit.unwrap_or(DEFAULT_LIMIT);
    if !(1..=MAX_LIMIT).contains(&limit) {
        return Err(ApiError::invalid_request("limit must be between 1 and 100"));
    }
    let before = match params.before.as_deref() {
        None => None,
        Some(raw) => {
            let decoded = decode_before(raw);
            Some(decoded.ok_or_else(|| ApiError::invalid_request("invalid before"))?)
        }
    };
    let youtube_channels = match params.group {
        None => None,
        Some(group) => match user_group(&state, user.id, group).await {
            Ok(group) => Some(group.channel_ids),
            Err(GroupOpError::NotFound) => return Err(ApiError::not_found("no such group")),
            Err(error) => return Err(ApiError::service_unavailable(error.message())),
        },
    };
    let failed = |_error| ApiError::service_unavailable("feed query failed");
    // Read before the page: an item discovered in between is then returned
    // twice (here and by the sync) rather than never.
    let sync_cursor = database
        .latest_feed_cursor(user.id)
        .await
        .map_err(failed)?
        .map(|cursor| feed_cursor(cursor.discovered_at, &cursor.service, &cursor.video_id));
    let query = NewestFeedQuery {
        before,
        youtube_channels,
        service: None,
        hide_watched: params.hide_watched,
        limit,
    };
    let rows = database
        .newest_feed(user.id, &query)
        .await
        .map_err(failed)?;
    let full = u32::try_from(rows.len()).is_ok_and(|count| count == limit);
    let next_before = rows.last().filter(|_| full).map(encode_before);
    let items = render_items(&state, database, &rows).await?;
    Ok(Json(AppFeed {
        items,
        next_before,
        sync_cursor,
    }))
}

#[cfg(test)]
#[path = "app_feed_tests.rs"]
mod app_feed_tests;
