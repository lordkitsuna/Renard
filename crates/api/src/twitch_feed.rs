//! The Twitch half of the web feed (twitch-feed-1): the stored broadcasts
//! of the user's followed Twitch channels (seen live by the poller, or
//! backfilled from their saved broadcasts) as feed items, with the same
//! kinds and artwork `/x/feed` gives them.

use extractor::Extractor;
use model::StreamItem;
use serde_json::Value;

use crate::config::ApiState;

/// The newest `limit` Twitch broadcasts of `user_id`'s follows, newest
/// first. Best-effort: a failed lookup gives no Twitch items, so the feed
/// still shows its YouTube part.
pub async fn twitch_feed_items<E>(
    state: &ApiState<E>,
    db: &db::Db,
    user_id: uuid::Uuid,
    limit: u32,
) -> Vec<StreamItem>
where
    E: Extractor + Send + Sync + 'static,
{
    let query = db::NewestFeedQuery {
        before: None,
        youtube_channels: None,
        service: Some("twitch".to_owned()),
        hide_watched: false,
        limit,
    };
    let Ok(rows) = db.newest_feed(user_id, &query).await else {
        return Vec::new();
    };
    let Ok(values) = crate::x_feed::render_items(state, db, &rows).await else {
        return Vec::new();
    };
    values.iter().filter_map(twitch_stream_item).collect()
}

/// One rendered Twitch feed value (`/x/feed`'s form) as a feed item: a
/// live stream links to the channel page and counts as live, a broadcast
/// with a VOD links to the VOD, one without (archive off, expired) to the
/// channel. `None` without a usable channel login.
pub fn twitch_stream_item(value: &Value) -> Option<StreamItem> {
    let text = |key: &str| {
        value[key]
            .as_str()
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    let login = text("login")?;
    let channel = format!("/ui/tw/{login}");
    let kind = value["kind"].as_str().unwrap_or("ended");
    let vod = text("vodId").filter(|id| id.len() <= 20 && id.bytes().all(|b| b.is_ascii_digit()));
    let (url, duration, views) = match (kind, vod) {
        ("live", _) => (channel.clone(), -1, value["viewers"].as_i64().unwrap_or(-1)),
        ("vod", Some(id)) => (
            format!("/ui/tw/v/{id}"),
            value["duration"]
                .as_i64()
                .filter(|secs| *secs >= 0)
                .unwrap_or(0),
            value["views"].as_i64().unwrap_or(-1),
        ),
        // Unknown length: 0, never -1, which the feed reads as live.
        _ => (channel.clone(), 0, -1),
    };
    Some(StreamItem {
        url: Some(url),
        r#type: Some("stream".to_owned()),
        title: Some(text("title").unwrap_or_else(|| "Untitled broadcast".to_owned())),
        thumbnail: text("thumbnail"),
        uploader_name: Some(text("uploaderName").unwrap_or_else(|| login.clone())),
        uploader_url: Some(channel),
        uploader_avatar: text("uploaderAvatar"),
        uploaded_date: None,
        short_description: None,
        duration,
        views,
        uploaded: value["startedMs"].as_i64().unwrap_or(-1),
        uploader_verified: false,
        is_short: false,
        is_live: kind == "live",
        ..StreamItem::default()
    })
}

#[cfg(test)]
#[path = "twitch_feed_tests.rs"]
mod tests;
