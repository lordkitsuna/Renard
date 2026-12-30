//! Twitch VOD lookups: listing a channel's saved broadcasts and fetching
//! one VOD's playback data (usher master playlist plus metadata).
//!
//! The VOD token comes from the web player's persisted `PlaybackAccessToken`
//! query (see [`gql::VOD_TOKEN_PERSISTED_HASH`]); the master playlist is the
//! usher `/vod/{id}.m3u8` endpoint, fetched like the live one through
//! [`TwitchSource::fetch_manifest`]. Media segments in that playlist live on
//! rotating CloudFront hosts; resolving them is the proxy layer's job, not
//! this module's.

use crate::error::SourceError;
use crate::twitch::TwitchSource;
use crate::twitch::gql::GqlPlaybackToken;
use crate::twitch::gql::{
    GqlResponse, GqlVideo, GqlVideoConnection, VOD_LIST_QUERY, VOD_TOKEN_PERSISTED_HASH,
    persisted_extensions,
};
use crate::twitch::parse_utc_z;

/// How many VODs one `list_vods` page holds.
const PAGE_SIZE: i64 = 30;

/// Upper bound of `videos(first:)` we are willing to ask for; the window
/// trick (see [`TwitchSource::list_vods`]) stops paging beyond this.
const MAX_SCAN: i64 = 100;

/// VOD retention we assume, in milliseconds. Assumption, not an API
/// guarantee: Twitch keeps saved broadcasts for 60 days (partners
/// longer), and neither the GQL token response nor the usher playlist
/// exposes a per-VOD expiry, so we report `publishedAt + 60 days`.
const VOD_RETENTION_MS: i64 = 60 * 24 * 60 * 60 * 1000;

/// One saved broadcast from [`TwitchSource::list_vods`].
#[derive(Debug, Clone)]
pub struct VodItem {
    /// Numeric VOD id (the same id usher URLs take).
    pub id: String,
    /// Stream title, when Twitch provides one.
    pub title: Option<String>,
    /// Publish time as epoch milliseconds.
    pub created_at_ms: Option<i64>,
    /// Duration in seconds.
    pub length_seconds: Option<i64>,
    /// Views at the time of the lookup.
    pub view_count: Option<i64>,
    /// Thumbnail URL template (`{w}x{h}` placeholders included).
    pub thumbnail: Option<String>,
    /// Game the broadcast was filed under.
    pub game: Option<String>,
}

/// One page of [`TwitchSource::list_vods`].
#[derive(Debug, Clone)]
pub struct VodListPage {
    /// The page's items, newest first.
    pub items: Vec<VodItem>,
    /// Opaque cursor for the next page; `None` at the end (or past the
    /// scan bound Twitch's `videos` connection allows).
    pub next_cursor: Option<String>,
}

/// A muted (copyrighted-audio) span inside a VOD.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MutedSegment {
    /// Offset of the span start, in seconds.
    pub start_seconds: i64,
    /// Length of the span, in seconds.
    pub length_seconds: i64,
}

/// One VOD's page metadata, from [`TwitchSource::vod_details`]: one GQL
/// request, no playback token.
#[derive(Debug, Clone)]
pub struct VodDetails {
    /// Stream title, when Twitch provides one.
    pub title: Option<String>,
    /// Channel login that owns the VOD (empty when unknown).
    pub channel_login: String,
    /// Duration in seconds.
    pub length_seconds: Option<i64>,
    /// Publish time as epoch milliseconds.
    pub created_at_ms: i64,
    /// When the VOD stops being available; see [`VOD_RETENTION_MS`] for why
    /// this is an assumption.
    pub expires_at_ms: i64,
    /// Muted spans; always empty (see [`VodPlayback::muted_segments`]).
    pub muted_segments: Vec<MutedSegment>,
}

/// Everything the playback routes need for one VOD.
#[derive(Debug, Clone)]
pub struct VodPlayback {
    /// The usher master playlist, verbatim.
    pub master_text: String,
    /// Stream title, when Twitch provides one.
    pub title: Option<String>,
    /// Channel login that owns the VOD (empty when unknown).
    pub channel_login: String,
    /// Duration in seconds.
    pub length_seconds: Option<i64>,
    /// Publish time as epoch milliseconds.
    pub created_at_ms: i64,
    /// When the VOD stops being available; see [`VOD_RETENTION_MS`] for why
    /// this is an assumption.
    pub expires_at_ms: i64,
    /// Muted spans. Empty: with the public web client id the GQL API exposes
    /// neither `videoPlayerMutedSegments` nor `Video.mutedSegments` (both
    /// probed against the live endpoint), and the master playlist does not
    /// carry them either — the muted rendition only shows up as separate
    /// variants for the proxy layer to follow.
    pub muted_segments: Vec<MutedSegment>,
}

impl TwitchSource {
    /// Lists saved broadcasts of `login`, newest first, 30 per page.
    /// `cursor` is the opaque cursor of the previous page (see
    /// [`VodListPage`]); `None` starts at the newest.
    ///
    /// Twitch's cursor-capable list is the persisted
    /// `FilterableVideoTower_Videos` query, but from a non-browser client
    /// every cursor request answers `IntegrityCheckFailed` (probed), while
    /// the plain `videos` connection takes no cursor. So the cursor here is
    /// an offset (`"o<skip>"`): each request fetches offset + page + 1
    /// items and slices, which works until the scan bound ([`MAX_SCAN`]).
    /// Unknown logins give [`SourceError::NotFound`]; 429 gives
    /// [`SourceError::Throttled`].
    pub async fn list_vods(
        &self,
        login: &str,
        cursor: Option<&str>,
    ) -> Result<VodListPage, SourceError> {
        let offset = match parse_cursor(cursor) {
            Some(offset) => offset,
            None => return Err(SourceError::Other("bad twitch vod cursor".to_owned())),
        };
        if offset >= MAX_SCAN {
            return Ok(VodListPage {
                items: Vec::new(),
                next_cursor: None,
            });
        }
        // One item beyond the page answers whether a next page exists.
        let first = (offset + PAGE_SIZE + 1).min(MAX_SCAN);
        let parsed = self
            .gql(
                "VodTower",
                serde_json::json!({ "login": login, "first": first }),
                Some(VOD_LIST_QUERY),
                None,
            )
            .await?;
        let connection = vod_connection(parsed)?;
        let edges = connection.edges;
        let mut items = Vec::new();
        for edge in edges.iter().skip(offset as usize).take(PAGE_SIZE as usize) {
            if let Some(node) = &edge.node {
                items.push(vod_item(node));
            }
        }
        // Null nodes are skipped above, so compare positions, not item counts.
        let next_cursor = if offset + PAGE_SIZE < edges.len() as i64 {
            Some(format_cursor(offset + PAGE_SIZE))
        } else {
            None
        };
        Ok(VodListPage { items, next_cursor })
    }

    /// Playback data for one VOD: [`Self::vod_details`] and then
    /// [`Self::vod_master`] (three requests). Unknown or deleted VODs give
    /// [`SourceError::NotFound`]; 429 gives [`SourceError::Throttled`].
    pub async fn vod_playback(&self, vod_id: &str) -> Result<VodPlayback, SourceError> {
        let details = self.vod_details(vod_id).await?;
        let master_text = self.vod_master(vod_id).await?;
        Ok(VodPlayback {
            master_text,
            title: details.title,
            channel_login: details.channel_login,
            length_seconds: details.length_seconds,
            created_at_ms: details.created_at_ms,
            expires_at_ms: details.expires_at_ms,
            muted_segments: details.muted_segments,
        })
    }

    /// The metadata of one VOD for its page and info route, without the
    /// playback token or playlist (one GQL request): a VOD the viewer may
    /// not play (subscriber-only) only fails once playback asks for
    /// [`Self::vod_master`]. Unknown or deleted VODs give
    /// [`SourceError::NotFound`]; 429 gives [`SourceError::Throttled`].
    pub async fn vod_details(&self, vod_id: &str) -> Result<VodDetails, SourceError> {
        if !is_vod_id(vod_id) {
            return Err(SourceError::NotFound);
        }
        let video = self.vod_meta(vod_id).await?;
        // A VOD without a publish time should not happen; without one the
        // expiry we promise is meaningless, so refuse instead of guessing.
        let created_at_ms = video
            .published_at
            .as_deref()
            .and_then(parse_utc_z)
            .ok_or_else(|| SourceError::Unavailable {
                reason: "vod has no publish time".to_owned(),
            })?;
        Ok(VodDetails {
            title: video.title.clone(),
            channel_login: video
                .owner
                .as_ref()
                .and_then(|owner| owner.login.clone())
                .unwrap_or_default(),
            length_seconds: video.length_seconds,
            created_at_ms,
            expires_at_ms: created_at_ms + VOD_RETENTION_MS,
            muted_segments: Vec::new(),
        })
    }

    /// The usher master playlist of one VOD, verbatim: the web player's VOD
    /// access token, then the playlist fetched with it (two requests).
    /// Unknown, deleted or unplayable VODs give [`SourceError::NotFound`];
    /// 429 gives [`SourceError::Throttled`].
    pub async fn vod_master(&self, vod_id: &str) -> Result<String, SourceError> {
        if !is_vod_id(vod_id) {
            return Err(SourceError::NotFound);
        }
        let token = self.vod_token(vod_id).await?;
        let master_url = self.vod_usher_master_url(vod_id, &token)?;
        self.fetch_manifest(&master_url).await
    }

    /// One VOD's listing data (lib-5: the artwork and length of a finished
    /// broadcast). Its `thumbnail` is Twitch's `{width}x{height}` template,
    /// or a placeholder outside the Twitch CDN while the VOD is processing.
    /// Unknown or deleted VODs give [`SourceError::NotFound`].
    pub async fn vod_info(&self, vod_id: &str) -> Result<VodItem, SourceError> {
        if !is_vod_id(vod_id) {
            return Err(SourceError::NotFound);
        }
        let video = self.vod_meta(vod_id).await?;
        Ok(vod_item(&video))
    }

    /// When a VOD published at `created_at_ms` stops being available.
    #[must_use]
    pub fn vod_expires_at(created_at_ms: i64) -> i64 {
        created_at_ms + VOD_RETENTION_MS
    }

    /// Metadata for one VOD via the plain `video(id:)` lookup. The id is
    /// inlined (validated digits only above) because that is the exact
    /// shape probed against the live endpoint.
    async fn vod_meta(&self, vod_id: &str) -> Result<GqlVideo, SourceError> {
        let query = format!(
            "query VodData {{ video(id: \"{}\") {{ id title publishedAt lengthSeconds \
             viewCount previewThumbnailURL game {{ displayName }} owner {{ login }} }} }}",
            vod_id
        );
        let parsed = self
            .gql("VodData", serde_json::json!({}), Some(&query), None)
            .await?;
        let data = parsed
            .data
            .ok_or_else(|| SourceError::Other("twitch vod response has no data".to_owned()))?;
        data.video.ok_or(SourceError::NotFound)
    }

    /// The VOD playback access token via the web player's persisted
    /// `PlaybackAccessToken` query.
    async fn vod_token(&self, vod_id: &str) -> Result<GqlPlaybackToken, SourceError> {
        let parsed = self
            .gql(
                "PlaybackAccessToken",
                serde_json::json!({
                    "isLive": false,
                    "login": "",
                    "isVod": true,
                    "vodID": vod_id,
                    "playerType": "embed",
                    "platform": "site"
                }),
                None,
                Some(persisted_extensions(VOD_TOKEN_PERSISTED_HASH)),
            )
            .await?;
        let data = parsed
            .data
            .ok_or_else(|| SourceError::Other("twitch vod token has no data".to_owned()))?;
        data.vod_playback_token.ok_or(SourceError::NotFound)
    }

    /// The usher VOD master-playlist URL for `vod_id` with `token`. Only
    /// the parameters the probed request needed are sent.
    fn vod_usher_master_url(
        &self,
        vod_id: &str,
        token: &GqlPlaybackToken,
    ) -> Result<String, SourceError> {
        let random = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .subsec_nanos()
            % 10_000;
        let mut url = self.usher_url.clone();
        url.set_path(&format!("/vod/{vod_id}.m3u8"));
        url.set_query(None);
        url.query_pairs_mut()
            .append_pair("allow_source", "true")
            .append_pair("allow_audio_only", "true")
            .append_pair("p", &random.to_string())
            .append_pair("sig", &token.signature)
            .append_pair("token", &token.value);
        Ok(url.to_string())
    }
}

/// Whether `vod_id` is a VOD id: a non-empty run of digits (the id is
/// inlined into the metadata query and the usher path).
fn is_vod_id(vod_id: &str) -> bool {
    !vod_id.is_empty() && vod_id.bytes().all(|byte| byte.is_ascii_digit())
}

/// Pulls `data.user.videos` out of a list response, mapping a `null` user
/// (unknown login) to [`SourceError::NotFound`].
fn vod_connection(parsed: GqlResponse) -> Result<GqlVideoConnection, SourceError> {
    let data = parsed
        .data
        .ok_or_else(|| SourceError::Other("twitch vod list has no data".to_owned()))?;
    let user = data.user.ok_or(SourceError::NotFound)?;
    user.videos
        .ok_or_else(|| SourceError::Other("twitch vod list unavailable".to_owned()))
}

/// Converts a GQL node into the public item.
fn vod_item(node: &GqlVideo) -> VodItem {
    VodItem {
        id: node.id.clone(),
        title: node.title.clone(),
        created_at_ms: node.published_at.as_deref().and_then(parse_utc_z),
        length_seconds: node.length_seconds,
        view_count: node.view_count,
        thumbnail: node.preview_thumbnail_url.clone(),
        game: node
            .game
            .as_ref()
            .and_then(|game| game.display_name.clone()),
    }
}

/// Parses our opaque offset cursor (`"o<digits>"`); `None` means the first
/// page, so only a malformed cursor yields `None` from the checked form.
pub(crate) fn parse_cursor(cursor: Option<&str>) -> Option<i64> {
    match cursor {
        None => Some(0),
        Some(rest) => rest
            .strip_prefix('o')
            .and_then(|digits| digits.parse::<i64>().ok())
            .filter(|offset| *offset >= 0),
    }
}

/// Builds the opaque cursor for the page starting at `offset`.
pub(crate) fn format_cursor(offset: i64) -> String {
    format!("o{offset}")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::tests::Stub;
    use super::*;

    fn vod_node(id: &str) -> serde_json::Value {
        json!({
            "id": id,
            "title": format!("Stream {id}"),
            "publishedAt": "2026-11-14T10:03:52Z",
            "lengthSeconds": 52775,
            "viewCount": 6166564,
            "previewThumbnailURL": "https://thumb.example/{w}x{h}",
            "game": { "displayName": "League of Legends" },
            "owner": { "login": "caedrel" }
        })
    }

    fn list_body(ids: &[&str]) -> String {
        json!({ "data": { "user": { "id": "9", "videos": { "edges": ids
            .iter()
            .map(|id| json!({ "node": vod_node(id) }))
            .collect::<Vec<_>>() } } } }
        )
        .to_string()
    }

    #[tokio::test]
    async fn list_vods_returns_items_and_no_cursor_on_a_short_page() {
        let stub = Stub::start().await;
        stub.push(200, &list_body(&["100", "101"]));
        let page = stub
            .source()
            .list_vods("caedrel", None)
            .await
            .expect("the list succeeds");
        assert_eq!(page.items.len(), 2, "both items are returned");
        let first = &page.items[0];
        assert_eq!(first.id, "100");
        assert_eq!(first.title.as_deref(), Some("Stream 100"));
        assert_eq!(first.length_seconds, Some(52775));
        assert_eq!(first.view_count, Some(6166564));
        assert_eq!(first.game.as_deref(), Some("League of Legends"));
        assert_eq!(
            first.thumbnail.as_deref(),
            Some("https://thumb.example/{w}x{h}")
        );
        assert_eq!(
            first.created_at_ms,
            Some(1_794_650_632_000),
            "publishedAt parses to epoch millis"
        );
        assert!(page.next_cursor.is_none(), "a short page has no cursor");
        assert_eq!(stub.request_count(), 1, "one request per page");
    }

    #[tokio::test]
    async fn list_vods_applies_the_offset_cursor() {
        let stub = Stub::start().await;
        stub.push(200, &list_body(&["100", "101", "102"]));
        let page = stub
            .source()
            .list_vods("caedrel", Some(&format_cursor(2)))
            .await
            .expect("the list succeeds");
        assert_eq!(page.items.len(), 1, "two items are skipped");
        assert_eq!(page.items[0].id, "102");
        assert!(page.next_cursor.is_none(), "the tail has no cursor");
    }

    #[tokio::test]
    async fn list_vods_cursor_follows_positions_not_item_counts() {
        let stub = Stub::start().await;
        // A full page of 30 positions, one of them a null node, and nothing
        // beyond it: there is no next page.
        let mut edges: Vec<serde_json::Value> = (0..29)
            .map(|i| json!({ "node": vod_node(&(100 + i).to_string()) }))
            .collect();
        edges.insert(5, json!({ "node": null }));
        let body = json!({ "data": { "user": { "id": "9", "videos": { "edges": edges } } } });
        stub.push(200, &body.to_string());
        let page = stub
            .source()
            .list_vods("caedrel", None)
            .await
            .expect("the list succeeds");
        assert_eq!(page.items.len(), 29, "the null node is skipped");
        assert!(
            page.next_cursor.is_none(),
            "no position beyond the page means no cursor, got {:?}",
            page.next_cursor
        );
    }

    #[test]
    fn negative_cursors_are_malformed() {
        assert_eq!(
            parse_cursor(Some("o-5")),
            None,
            "a negative offset is refused"
        );
        assert_eq!(parse_cursor(Some("o5")), Some(5), "a plain offset parses");
    }

    #[tokio::test]
    async fn list_vods_maps_unknown_login_to_not_found_and_429_to_throttled() {
        let stub = Stub::start().await;
        stub.push(200, &json!({ "data": { "user": null } }).to_string());
        let error = stub
            .source()
            .list_vods("nope", None)
            .await
            .expect_err("a null user is not found");
        assert!(
            matches!(error, SourceError::NotFound),
            "expected NotFound, got {error}"
        );
        stub.push(429, "{}");
        let error = stub
            .source()
            .list_vods("caedrel", None)
            .await
            .expect_err("429 throttles");
        assert!(
            matches!(error, SourceError::Throttled),
            "expected Throttled, got {error}"
        );
    }

    #[tokio::test]
    async fn list_vods_rejects_a_malformed_cursor_without_a_request() {
        let stub = Stub::start().await;
        let error = stub
            .source()
            .list_vods("caedrel", Some("junk"))
            .await
            .expect_err("a bad cursor fails");
        assert!(
            matches!(error, SourceError::Other(_)),
            "expected Other, got {error}"
        );
        assert_eq!(stub.request_count(), 0, "no request is made");
    }

    fn meta_body() -> String {
        json!({ "data": { "video": {
            "id": "100",
            "title": "Stream 100",
            "publishedAt": "2026-11-14T10:03:52Z",
            "lengthSeconds": 52775,
            "viewCount": 1,
            "previewThumbnailURL": "https://thumb.example/{w}x{h}",
            "game": { "displayName": "League of Legends" },
            "owner": { "login": "caedrel" }
        } } })
        .to_string()
    }

    fn token_body() -> String {
        json!({ "data": { "videoPlaybackAccessToken": {
            "value": "{\"channel\":\"caedrel\"}", "signature": "abc123"
        } } })
        .to_string()
    }

    const MASTER: &str = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=6000000\n\
         https://cdn.example/vod.m3u8\n";

    #[tokio::test]
    async fn vod_playback_combines_meta_token_and_master() {
        let stub = Stub::start().await;
        stub.push(200, &meta_body());
        stub.push(200, &token_body());
        stub.push_ct(200, MASTER, "application/vnd.apple.mpegurl");
        let playback = stub
            .playback_source()
            .vod_playback("100")
            .await
            .expect("playback succeeds");
        assert_eq!(playback.master_text, MASTER);
        assert_eq!(playback.title.as_deref(), Some("Stream 100"));
        assert_eq!(playback.channel_login, "caedrel");
        assert_eq!(playback.length_seconds, Some(52775));
        assert_eq!(playback.created_at_ms, 1_794_650_632_000);
        assert_eq!(
            playback.expires_at_ms,
            playback.created_at_ms + 60 * 24 * 60 * 60 * 1000,
            "expiry is the documented 60-day assumption"
        );
        assert!(
            playback.muted_segments.is_empty(),
            "muted segments are not exposed by the API"
        );
        assert_eq!(stub.request_count(), 3, "meta, token and master");
    }

    #[tokio::test]
    async fn vod_playback_maps_unknown_vod_and_missing_master_to_not_found() {
        let stub = Stub::start().await;
        stub.push(200, &json!({ "data": { "video": null } }).to_string());
        let error = stub
            .playback_source()
            .vod_playback("999")
            .await
            .expect_err("a null video is not found");
        assert!(
            matches!(error, SourceError::NotFound),
            "expected NotFound, got {error}"
        );
        stub.push(200, &meta_body());
        stub.push(200, &token_body());
        stub.push_ct(404, "gone", "application/json");
        let error = stub
            .playback_source()
            .vod_playback("100")
            .await
            .expect_err("a 404 master is not found");
        assert!(
            matches!(error, SourceError::NotFound),
            "expected NotFound, got {error}"
        );
    }

    #[tokio::test]
    async fn vod_details_makes_one_request_and_vod_master_two() {
        let stub = Stub::start().await;
        stub.push(200, &meta_body());
        let details = stub
            .playback_source()
            .vod_details("100")
            .await
            .expect("details succeed");
        assert_eq!(details.title.as_deref(), Some("Stream 100"));
        assert_eq!(details.channel_login, "caedrel");
        assert_eq!(details.created_at_ms, 1_794_650_632_000);
        assert_eq!(stub.request_count(), 1, "the metadata only");

        stub.push(200, &token_body());
        stub.push_ct(200, MASTER, "application/vnd.apple.mpegurl");
        let master = stub
            .playback_source()
            .vod_master("100")
            .await
            .expect("the master succeeds");
        assert_eq!(master, MASTER);
        assert_eq!(stub.request_count(), 3, "token and master on top");
    }

    #[tokio::test]
    async fn vod_master_of_an_unplayable_vod_is_not_found() {
        let stub = Stub::start().await;
        stub.push(
            200,
            &json!({ "data": { "videoPlaybackAccessToken": null } }).to_string(),
        );
        let error = stub
            .playback_source()
            .vod_master("100")
            .await
            .expect_err("no token, no master");
        assert!(
            matches!(error, SourceError::NotFound),
            "expected NotFound, got {error}"
        );
        assert_eq!(stub.request_count(), 1, "no usher request without a token");
    }

    #[tokio::test]
    async fn vod_playback_rejects_a_non_numeric_id_without_a_request() {
        let stub = Stub::start().await;
        let error = stub
            .playback_source()
            .vod_playback("../../etc/passwd")
            .await
            .expect_err("a non-numeric id fails");
        assert!(
            matches!(error, SourceError::NotFound),
            "expected NotFound, got {error}"
        );
        assert_eq!(stub.request_count(), 0, "no request is made");
    }

    #[tokio::test]
    #[ignore = "requires network access to Twitch"]
    async fn net_twitch_vod() {
        let source = TwitchSource::web();
        let page = source
            .list_vods("Caedrel", None)
            .await
            .expect("the vod list works");
        assert!(!page.items.is_empty(), "Caedrel has saved broadcasts");
        let id = page.items[0].id.clone();
        let playback = source
            .vod_playback(&id)
            .await
            .unwrap_or_else(|error| panic!("playback of {id} works: {error}"));
        assert!(
            playback.master_text.contains("#EXTM3U"),
            "the master is an HLS playlist: {:.80}",
            playback.master_text
        );
        assert_eq!(playback.channel_login, "caedrel");
        assert!(
            playback.expires_at_ms > playback.created_at_ms,
            "expiry is after publication"
        );
    }
}
