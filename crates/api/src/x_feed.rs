//! The feed-contract /x endpoints: /x/feed with a discovery cursor,
//! /x/streams/{service}/{id} with feed metadata, and /x/subscriptions.

use std::time::{SystemTime, UNIX_EPOCH};

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use time::OffsetDateTime;

use extractor::Extractor;
use model::streams::Streams;
use model::video_id::VideoId;

use crate::accounts::NOT_ENABLED;
use crate::api_error::ApiError;
use crate::config::ApiState;
use crate::feed::session_user;
use crate::proxy_images::{proxy_any_image, proxy_image};
use crate::stream_urls::proxy_streams;

/// The query parameters of /x/feed.
#[derive(Deserialize)]
pub(crate) struct XFeedQuery {
    /// The lower bound on discovered_at, in epoch milliseconds.
    since: Option<i64>,
    /// An opaque cursor from a previous response.
    cursor: Option<String>,
    /// The page size, 1..=200.
    limit: Option<u32>,
    /// Comma-separated `service:channelId` entries to restrict the feed to.
    channels: Option<String>,
    /// The session token; wins over the Authorization header.
    #[serde(rename = "authToken")]
    auth_token: Option<String>,
}

/// `GET /x/feed`: the user's feed in discovery order, cursor-paged.
pub(crate) async fn x_feed<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Query(params): Query<XFeedQuery>,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let Some(db) = &state.db else {
        return Err(ApiError::not_found(NOT_ENABLED).user_facing());
    };
    let user = session_user(&state, params.auth_token.as_deref(), &headers).await?;
    let limit = params.limit.unwrap_or(100);
    if limit == 0 || limit > 200 {
        return Err(ApiError::invalid_request("limit must be between 1 and 200").user_facing());
    }
    let since = match params.since {
        None => None,
        Some(millis) => Some(
            OffsetDateTime::from_unix_timestamp_nanos(i128::from(millis).saturating_mul(1_000_000))
                .map_err(|_| ApiError::invalid_request("since is out of range").user_facing())?,
        ),
    };
    let mut channels: Vec<(String, String)> = Vec::new();
    if let Some(list) = params.channels.as_deref().filter(|list| !list.is_empty()) {
        for entry in list.split(',') {
            let Some((service, id)) = entry.split_once(':') else {
                return Err(ApiError::invalid_request(
                    "channels entries must look like service:channelId",
                )
                .user_facing());
            };
            if (!matches!(service, "youtube" | "twitch")) || id.is_empty() {
                return Err(ApiError::invalid_request(
                    "channels entries must look like service:channelId",
                )
                .user_facing());
            }
            channels.push((service.to_string(), id.to_string()));
        }
    }
    let cursor = match params.cursor.as_deref() {
        None => None,
        Some(raw) => Some(decode_cursor(raw)?),
    };
    let rows = db
        .x_feed(user.id, &channels, since, cursor, limit)
        .await
        .map_err(|_| ApiError::unavailable("feed query failed").user_facing())?;
    let items = render_items(&state, db, &rows).await?;
    let next_cursor = if items.len() as u32 == limit {
        let last = rows.last().expect("a full page has a last row");
        Some(feed_cursor(
            last.discovered_at,
            &last.service,
            &last.video_id,
        ))
    } else {
        None
    };
    let response =
        Json(serde_json::json!({ "items": items, "nextCursor": next_cursor })).into_response();
    Ok(response)
}

/// The feed form of stored feed rows (`/x/feed` and `/x/feed/items`):
/// the stored item plus feed metadata, kinds, flags and artwork.
pub(crate) async fn render_items<E>(
    state: &ApiState<E>,
    db: &db::Db,
    rows: &[db::XFeedItem],
) -> Result<Vec<serde_json::Value>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let live_rows = db::twitch_live_flags(db.pool(), &twitch_channels(rows))
        .await
        .map_err(|_| ApiError::unavailable("live lookup failed").user_facing())?;
    let live_by_channel: std::collections::HashMap<&str, &db::TwitchLiveRow> = live_rows
        .iter()
        .map(|row| (row.channel_id.as_str(), row))
        .collect();
    let youtube_ids: Vec<String> = rows
        .iter()
        .filter(|row| row.service == "youtube")
        .map(|row| row.video_id.clone())
        .collect();
    let flags = db
        .item_flags("youtube", &youtube_ids)
        .await
        .map_err(|_| ApiError::unavailable("flag lookup failed").user_facing())?;
    // lib-6: YouTube streams that are live right now.
    let youtube_live = db
        .youtube_live_by_video(&youtube_ids)
        .await
        .map_err(|_| ApiError::unavailable("live lookup failed").user_facing())?;
    // lib-4: Twitch items older than their payload's artwork fields fall
    // back to the channel's refreshed display data.
    let twitch_meta = db
        .channel_meta("twitch", &twitch_channels(rows))
        .await
        .map_err(|_| ApiError::unavailable("channel lookup failed").user_facing())?;
    let now_millis = now_millis();
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let mut value = stored_item_value(
            &row.payload,
            &state.public_url_proxy_base,
            state.hash_secret.as_deref(),
        );
        let upcoming = row.uploaded_ms > now_millis;
        value["service"] = serde_json::json!(row.service);
        value["id"] = serde_json::json!(row.video_id);
        value["channelId"] = serde_json::json!(row.channel_id);
        let discovered_ms = row.discovered_at.unix_timestamp_nanos() / 1_000_000;
        value["discoveredAt"] = serde_json::json!(discovered_ms);
        if row.service == "twitch" {
            // A Twitch row is the live item of one stream: it is live while a
            // `twitch_live` row for the channel still carries the same start.
            let live = live_by_channel
                .get(row.channel_id.as_str())
                .filter(|live| live.started_ms == row.uploaded_ms);
            value["kind"] =
                serde_json::json!(twitch_kind(&row.payload, live.is_some(), now_millis));
            value["live"] = serde_json::json!(live.is_some());
            value["startedMs"] = serde_json::json!(row.uploaded_ms);
            value["viewers"] = match live {
                Some(live) => serde_json::json!(live.viewers),
                None => serde_json::Value::Null,
            };
            twitch_artwork(
                &mut value,
                &row.payload,
                twitch_meta.get(&row.channel_id),
                live,
                now_millis,
                &state.public_url_proxy_base,
                state.hash_secret.as_deref(),
            );
        } else if let Some(live) = youtube_live.get(&row.video_id) {
            value["kind"] = serde_json::json!("live");
            value["live"] = serde_json::json!(true);
            value["startedMs"] = serde_json::json!(live.started_ms);
            value["viewers"] = serde_json::json!(live.viewers);
        } else {
            value["kind"] = serde_json::json!(if upcoming { "upcoming" } else { "video" });
            value["live"] = serde_json::json!(false);
        }
        value["scheduledStartMs"] = serde_json::json!(if upcoming {
            Some(row.uploaded_ms)
        } else {
            None::<i64>
        });
        let known = if row.service == "youtube" {
            flags.get(&row.video_id).copied().unwrap_or_default()
        } else {
            db::ItemFlags::default()
        };
        value["membersOnly"] = serde_json::json!(known.members_only);
        value["ageRestricted"] = serde_json::json!(known.age_restricted);
        value["thumbnailFallback"] = serde_json::json!(thumbnail_fallback(
            &row.service,
            &row.video_id,
            &state.public_url_proxy_base,
            state.hash_secret.as_deref(),
        ));
        items.push(value);
    }
    Ok(items)
}

/// The proxied `hqdefault` picture of a YouTube video (feed-thumb-fallback):
/// a stored `thumbnail` may be a custom one whose signed query (`sqp`)
/// YouTube no longer accepts, while `hqdefault` exists for every video and
/// carries no query. `None` for Twitch rows and malformed ids.
fn thumbnail_fallback(
    service: &str,
    video_id: &str,
    proxy_base: &str,
    hash_secret: Option<&str>,
) -> Option<String> {
    if service != "youtube" {
        return None;
    }
    let video_id = VideoId::try_new(video_id).ok()?;
    Some(crate::proxy_images::proxy_image_str(
        &format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", video_id.as_str()),
        proxy_base,
        hash_secret,
    ))
}

/// The most keys one `/x/feed/items` request may name.
const MAX_ITEM_KEYS: usize = 100;

/// The query parameters of /x/feed/items.
#[derive(Deserialize)]
pub(crate) struct XFeedItemsQuery {
    /// Comma-separated `service:channelId:id` keys.
    ids: Option<String>,
    /// The session token; wins over the Authorization header.
    #[serde(rename = "authToken")]
    auth_token: Option<String>,
}

/// `GET /x/feed/items?ids=service:channelId:id,...` (lib-5): the current
/// feed form of stored items, from the database only, for a library that
/// holds items whose state changes later (a Twitch broadcast that ended,
/// flags learned after discovery). Keys that are not stored for the user's
/// subscriptions are listed under `missing`, in request order.
pub(crate) async fn x_feed_items<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Query(params): Query<XFeedItemsQuery>,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let Some(db) = &state.db else {
        return Err(ApiError::not_found(NOT_ENABLED).user_facing());
    };
    let user = session_user(&state, params.auth_token.as_deref(), &headers).await?;
    let raw = params.ids.unwrap_or_default();
    let mut keys: Vec<(String, String, String)> = Vec::new();
    for entry in raw.split(',').filter(|entry| !entry.is_empty()) {
        let mut parts = entry.splitn(3, ':');
        let (Some(service), Some(channel_id), Some(id)) =
            (parts.next(), parts.next(), parts.next())
        else {
            return Err(ApiError::invalid_request(
                "ids entries must look like service:channelId:id",
            )
            .user_facing());
        };
        if !matches!(service, "youtube" | "twitch") || channel_id.is_empty() || id.is_empty() {
            return Err(ApiError::invalid_request(
                "ids entries must look like service:channelId:id",
            )
            .user_facing());
        }
        let key = (service.to_owned(), channel_id.to_owned(), id.to_owned());
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    if keys.is_empty() || keys.len() > MAX_ITEM_KEYS {
        return Err(ApiError::invalid_request("ids must name 1 to 100 items").user_facing());
    }
    let rows = db
        .x_feed_items_by_keys(user.id, &keys)
        .await
        .map_err(|_| ApiError::unavailable("item lookup failed").user_facing())?;
    let missing: Vec<String> = keys
        .iter()
        .filter(|(service, channel_id, id)| {
            !rows.iter().any(|row| {
                &row.service == service && &row.channel_id == channel_id && &row.video_id == id
            })
        })
        .map(|(service, channel_id, id)| format!("{service}:{channel_id}:{id}"))
        .collect();
    let items = render_items(&state, db, &rows).await?;
    Ok(Json(serde_json::json!({ "items": items, "missing": missing })).into_response())
}

/// `GET /x/streams/{service}/{id}`: the stream metadata with feed metadata.
pub(crate) async fn x_streams<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Path((service, video_id)): Path<(String, String)>,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    if service == "twitch" {
        return crate::x_twitch::x_twitch_streams(&state, &video_id).await;
    }
    if service != "youtube" {
        return Err(ApiError::not_found("unsupported service").user_facing());
    }
    let id =
        VideoId::try_new(&video_id).map_err(|_| ApiError::invalid_request("invalid video ID"))?;
    // The viewer's own fetch, as in /streams (x-streams-viewer): a session
    // or API key fetches as its user, so a linked service passes the guest
    // bot check too. Every media and image URL goes through the proxy.
    let viewer = Box::pin(crate::viewer_streams::viewer_streams(&state, &headers, &id))
        .await
        .map_err(|error| ApiError::from(error).with_reason_status())?;
    let signed_in = viewer.signed_in;
    let streams = proxy_streams(
        viewer.streams,
        &state.public_url_proxy_base,
        state.hash_secret.as_deref(),
    );
    let streams = crate::streams::with_sabr_dash(streams, &state, &id);
    let now_millis = now_millis();
    let kind = stream_kind(&streams, now_millis);
    let upcoming = kind == "upcoming";
    let channel_id = streams
        .uploader_url
        .as_deref()
        .and_then(|url| url.strip_prefix("/channel/"))
        .filter(|id| !id.is_empty())
        .map(str::to_string);
    let mut value = serde_json::to_value(&streams).expect("the streams value serializes");
    value["service"] = serde_json::json!("youtube");
    value["id"] = serde_json::json!(video_id);
    value["channelId"] = serde_json::json!(channel_id);
    value["kind"] = serde_json::json!(kind);
    value["scheduledStartMs"] = serde_json::json!(if upcoming {
        Some(streams.uploaded)
    } else {
        None::<i64>
    });
    // The anonymous player answered with streams (fresh or cached), so
    // the video is neither members-only nor age-restricted; an upcoming
    // video has not been checked yet, and a signed-in answer says nothing
    // about guests.
    let known = (!upcoming && !signed_in).then_some(false);
    value["membersOnly"] = serde_json::json!(known);
    value["ageRestricted"] = serde_json::json!(known);
    let mut response = Json(value).into_response();
    let answer = response.headers_mut();
    answer.insert(
        header::VARY,
        HeaderValue::from_static("Cookie, Authorization"),
    );
    if signed_in {
        // The user's own answer: never kept by a shared cache.
        answer.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, no-store"),
        );
    }
    Ok(response)
}

/// The query parameters of /x/subscriptions.
#[derive(Deserialize)]
pub(crate) struct XSubscriptionsQuery {
    /// The session token; wins over the Authorization header.
    #[serde(rename = "authToken")]
    auth_token: Option<String>,
}

/// `GET /x/subscriptions`: the user's subscriptions with availability.
pub(crate) async fn x_subscriptions<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Query(params): Query<XSubscriptionsQuery>,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let Some(db) = &state.db else {
        return Err(ApiError::not_found(NOT_ENABLED).user_facing());
    };
    let user = session_user(&state, params.auth_token.as_deref(), &headers).await?;
    let subscriptions = db
        .x_subscriptions(user.id)
        .await
        .map_err(|_| ApiError::unavailable("subscription lookup failed").user_facing())?;
    // lib-3: the background-refreshed channel display data, by service.
    let mut meta = std::collections::HashMap::new();
    for service in ["youtube", "twitch"] {
        let ids: Vec<String> = subscriptions
            .iter()
            .filter(|subscription| subscription.service == service)
            .map(|subscription| subscription.channel_id.clone())
            .collect();
        let found = db
            .channel_meta(service, &ids)
            .await
            .map_err(|_| ApiError::unavailable("channel lookup failed").user_facing())?;
        meta.insert(service, found);
    }
    let image = |url: Option<String>| {
        proxy_any_image(
            url,
            &state.public_url_proxy_base,
            state.hash_secret.as_deref(),
        )
    };
    let items = subscriptions
        .into_iter()
        .map(|subscription| {
            let known = meta
                .get(subscription.service.as_str())
                .and_then(|found| found.get(&subscription.channel_id))
                .cloned()
                .unwrap_or_default();
            serde_json::json!({
                "service": subscription.service,
                "id": subscription.channel_id,
                "name": known.name.or(subscription.name),
                "avatar": image(known.avatar_url.or(subscription.avatar_url)),
                "available": subscription.gone_since.is_none(),
                "banner": image(known.banner_url),
                "description": known.description,
                "handle": known.handle.or(subscription.handle),
            })
        })
        .collect::<Vec<_>>();
    Ok(Json(items).into_response())
}

/// Fills a Twitch feed item's artwork (lib-4): `login`, `game`, uploader
/// name, avatar and link from the stored payload (or the channel's display
/// data for items stored before lib-4), and, while the broadcast is live,
/// the live preview as `thumbnail` / `thumbnails`. A finished broadcast
/// shows the channel avatar until lib-5 links its VOD.
fn twitch_artwork(
    value: &mut serde_json::Value,
    payload: &serde_json::Value,
    meta: Option<&db::ChannelMetaRow>,
    live: Option<&&db::TwitchLiveRow>,
    now_ms: i64,
    proxy_base: &str,
    hash_secret: Option<&str>,
) {
    let text = |key: &str| {
        payload[key]
            .as_str()
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    let login = text("login")
        .or_else(|| live.map(|row| row.login.clone()))
        .or_else(|| meta.and_then(|meta| meta.handle.clone()))
        .filter(|login| crate::twitch_art::usable_login(login));
    let name = text("uploaderName").or_else(|| meta.and_then(|meta| meta.name.clone()));
    let avatar = meta
        .and_then(|meta| meta.avatar_url.clone())
        .or_else(|| text("uploaderAvatar"));
    let avatar = proxy_any_image(avatar, proxy_base, hash_secret);
    value["login"] = serde_json::json!(login);
    value["game"] = serde_json::json!(text("game"));
    value["uploaderName"] = serde_json::json!(name);
    value["uploaderAvatar"] = serde_json::json!(avatar);
    value["uploaderUrl"] = serde_json::json!(login.as_ref().map(|login| format!("/ui/tw/{login}")));
    let kind = twitch_kind(payload, live.is_some(), now_ms);
    if kind == "vod" {
        value["vodId"] = payload["vodId"].clone();
        value["expiresAt"] = payload["expiresAt"].clone();
        if let Some(seconds) = payload["duration"].as_i64() {
            value["duration"] = serde_json::json!(seconds);
        }
    }
    let thumbnails = match (&login, live) {
        (Some(login), Some(_)) => {
            crate::twitch_art::live_thumbnails(login, now_ms, proxy_base, hash_secret)
        }
        _ if kind == "vod" => payload["vodThumbnail"]
            .as_str()
            .map(|template| crate::twitch_art::vod_thumbnails(template, proxy_base, hash_secret))
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    value["thumbnail"] = if thumbnails.is_empty() {
        serde_json::json!(avatar)
    } else {
        crate::twitch_art::main_thumbnail(&thumbnails)
    };
    value["thumbnails"] = serde_json::json!(thumbnails);
}

/// The kind of a Twitch broadcast item (lib-5): `live` while it streams,
/// `vod` once finished with a VOD that is neither gone nor expired, else
/// `ended` (no VOD: archiving off, deleted, expired, or stored before
/// lib-5).
fn twitch_kind(payload: &serde_json::Value, live: bool, now_ms: i64) -> &'static str {
    if live {
        return "live";
    }
    let has_vod = payload["vodId"].as_str().is_some_and(|id| !id.is_empty());
    let gone = payload["vodGone"].as_bool().unwrap_or(false);
    let expired = payload["expiresAt"]
        .as_i64()
        .is_some_and(|expires| expires <= now_ms);
    if has_vod && !gone && !expired {
        "vod"
    } else {
        "ended"
    }
}

/// The distinct Twitch channel ids on the page, for the live-state lookup.
fn twitch_channels(rows: &[db::XFeedItem]) -> Vec<String> {
    let mut ids: Vec<String> = rows
        .iter()
        .filter(|row| row.service == "twitch")
        .map(|row| row.channel_id.clone())
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

/// The stored feed payload as the item value, falling back to the raw payload
/// when it no longer parses as a StreamItem.
/// A stored feed payload as the stream item JSON, its thumbnail and
/// uploader avatar routed through the proxy like the Piped feed's.
fn stored_item_value(
    payload: &serde_json::Value,
    proxy_base: &str,
    hash_secret: Option<&str>,
) -> serde_json::Value {
    serde_json::from_value::<model::streams::StreamItem>(payload.clone())
        .ok()
        .map(|mut item| {
            item.thumbnail = proxy_image(item.thumbnail, proxy_base, hash_secret);
            item.uploader_avatar = proxy_image(item.uploader_avatar, proxy_base, hash_secret);
            serde_json::to_value(&item).expect("the item serializes")
        })
        .unwrap_or_else(|| payload.clone())
}

/// The current time in epoch milliseconds.
pub(crate) fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|age| age.as_millis() as i64)
        .unwrap_or(0)
}

/// The `kind` of a YouTube video whose streams were fetched.
pub(crate) fn stream_kind(streams: &Streams, now_millis: i64) -> &'static str {
    if streams.livestream {
        "live"
    } else if streams.uploaded > now_millis {
        "upcoming"
    } else {
        "video"
    }
}

/// The /x/feed cursor of an item.
pub(crate) fn feed_cursor(discovered_at: OffsetDateTime, service: &str, video_id: &str) -> String {
    encode_cursor(
        (discovered_at.unix_timestamp_nanos() / 1_000) as i64,
        service,
        video_id,
    )
}

/// Encodes the /x/feed cursor as `{discovered_at_micros}.{service}.{video_id}`;
/// the service is lowercase letters and the id is [A-Za-z0-9_-], so `.` never
/// appears inside a part.
fn encode_cursor(micros: i64, service: &str, video_id: &str) -> String {
    format!("{micros}.{service}.{video_id}")
}

/// Decodes an /x/feed cursor, 400 when it is not one.
fn decode_cursor(raw: &str) -> Result<db::XFeedCursor, ApiError> {
    let invalid = || ApiError::invalid_request("invalid cursor").user_facing();
    let mut parts = raw.splitn(3, '.');
    let micros = parts
        .next()
        .and_then(|part| part.parse::<i64>().ok())
        .ok_or_else(invalid)?;
    let service = parts
        .next()
        .filter(|part| !part.is_empty())
        .ok_or_else(invalid)?;
    let video_id = parts
        .next()
        .filter(|part| !part.is_empty())
        .ok_or_else(invalid)?;
    let discovered_at =
        OffsetDateTime::from_unix_timestamp_nanos(i128::from(micros).saturating_mul(1_000))
            .ok()
            .ok_or_else(invalid)?;
    Ok(db::XFeedCursor {
        discovered_at,
        service: service.to_string(),
        video_id: video_id.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_youtube_video_gets_a_thumbnail_fallback() {
        assert_eq!(
            thumbnail_fallback("youtube", "dQw4w9WgXcQ", "https://rp.example/proxy", None)
                .as_deref(),
            Some("https://rp.example/proxy/vi/dQw4w9WgXcQ/hqdefault.jpg?host=i.ytimg.com")
        );
        assert_eq!(
            thumbnail_fallback("twitch", "live-1000", "https://rp.example/proxy", None),
            None,
            "a Twitch item has no hqdefault"
        );
        assert_eq!(
            thumbnail_fallback("youtube", "../../x", "https://rp.example/proxy", None),
            None,
            "a malformed id builds no path"
        );
    }

    #[test]
    fn cursor_round_trips() {
        for (micros, video_id) in [
            (0, "dQw4w9WgXcQ"),
            (1_700_000_000_000_123, "abc_def-012"),
            // The year-9999 end of the range `time` can represent; bigger
            // values are not real timestamps and decode to a 400.
            (253_402_214_399_999_999, "z"),
        ] {
            let encoded = encode_cursor(micros, "youtube", video_id);
            let decoded = decode_cursor(&encoded).expect("the cursor decodes");
            assert_eq!(
                (decoded.discovered_at.unix_timestamp_nanos() / 1_000) as i64,
                micros
            );
            assert_eq!(decoded.service, "youtube");
            assert_eq!(decoded.video_id, video_id);
        }
    }

    #[test]
    fn cursors_reject_garbage() {
        for raw in [
            "",
            "1700000000000000",
            "1700000000000000.youtube",
            "x.youtube.v",
            "1700000000000000..v",
        ] {
            assert!(decode_cursor(raw).is_err(), "{raw:?} is not a valid cursor");
        }
    }
}
