//! Types for Twitch's public web GraphQL API ("GQL").
//!
//! The web client at twitch.tv talks to `https://gql.twitch.tv/gql` without
//! any account: every browser sends the public web client id in the
//! `Client-ID` header (the same value streamlink hard-codes), which is
//! enough for read-only lookups such as user and stream state.

use serde::Deserialize;
use serde::Serialize;

/// The public web Client-ID. Sent by every browser on twitch.tv (and by
/// streamlink), it is public and not a secret.
pub const WEB_CLIENT_ID: &str = "kimne78kx3ncx6brgo4mv6wki5h1ko";

/// The Client-ID of our own registered Twitch application, used for the
/// OAuth device flow and Helix user calls (see [`crate::twitch::oauth`]).
/// A public identifier, not a secret: the app is a public client (device
/// code grant) and has no client secret. The config file may override it.
pub const TWITCH_APP_CLIENT_ID: &str = "7ofip5pmry5lmnxd89p4rppbmx3zp4";

/// The GQL query used to look up users by login. Unknown logins come back as
/// `null` entries in `users`, so one request answers a whole batch.
pub const USERS_QUERY: &str = "query Users($logins: [String!]) { users(logins: $logins) { id \
     login displayName profileImageURL(width: 300) stream { id title viewersCount createdAt \
     type game { displayName } archiveVideo { id } } } }";

/// The GQL query of a search (twitch-search-1): matching channels and live
/// streams in one request. Twitch's own `searchFor` (what twitch.tv uses)
/// needs a client-integrity token; these two fields answer without one,
/// but only their first page (no cursor; `after` fails the integrity
/// check). Probed live 2026-12-25; up to 100 per field.
pub const SEARCH_QUERY: &str = "query Search($query: String!, $first: Int!) { \
     searchUsers(userQuery: $query, first: $first) { edges { node { id login displayName \
     description profileImageURL(width: 300) followers { totalCount } stream { id } } } } \
     searchStreams(userQuery: $query, first: $first) { edges { node { id title viewersCount \
     createdAt previewImageURL(width: 640, height: 360) game { displayName } \
     broadcaster { id login displayName profileImageURL(width: 300) } } } } }";

/// The GQL query for channel display data (lib-3), kept apart from
/// [`USERS_QUERY`] so a field Twitch drops can never break the live poll.
pub const USERS_META_QUERY: &str = "query UsersMeta($logins: [String!]) { users(logins: $logins) \
     { id login displayName description bannerImageURL profileImageURL(width: 300) } }";

/// How many channels go into one GQL batch request (the endpoint accepts
/// more, but 100 keeps requests small and matches the live-status cadence).
pub const BATCH_SIZE: usize = 100;

/// The GQL query for live playback: the short-lived playback access token
/// (a `value`/`signature` pair the usher playlist endpoint requires) plus
/// the channel's current stream metadata in the same request. A channel that
/// is offline comes back with `streamPlaybackAccessToken` and `stream` both
/// `null`; an unknown login with `user` itself `null`. Since 12-2026 Twitch
/// requires the `params` object (it rejected the old `platform` argument
/// with "params is required on field: streamPlaybackAccessToken").
pub const PLAYBACK_QUERY: &str = "query PlaybackAccessToken($name: String!) { \
     streamPlaybackAccessToken(channelName: $name, params: { platform: \"web\", \
     playerBackend: \"mediaplayer\", playerType: \"site\" }) { value signature } \
     user(login: $name) { id login displayName stream { id title viewersCount createdAt \
     type game { displayName } } } }";

/// Persisted-query hash of the web player's `PlaybackAccessToken` operation
/// for VODs. Sent as `extensions.persistedQuery` with the variables
/// `{"isLive": false, "login": "", "isVod": true, "vodID": <id>,
/// "playerType": "embed", "platform": "site"}`; the answer arrives as
/// `data.videoPlaybackAccessToken`. Probed against the live endpoint.
pub const VOD_TOKEN_PERSISTED_HASH: &str =
    "ed230aa1e33e07eebb8928504583da78a5173989fadfb1ac94be06a04f3cdbe9";

/// Plain (non-persisted) GQL query listing a channel's saved broadcasts,
/// newest first. `videos` has no cursor argument, so pagination is done by
/// fetching a window (see `vod::list_vods`). The `owner { login }` field
/// gives the channel login without a second request.
pub const VOD_LIST_QUERY: &str = "query VodTower($login: String!, $first: Int!) { user(login: \
     $login) { id videos(first: $first, type: ARCHIVE, sort: TIME) { edges { node { id title \
     publishedAt lengthSeconds viewCount previewThumbnailURL game { displayName } \
     owner { login } } } } } }";

/// Persisted-query hash of the web player's `VideoCommentsByOffsetOrCursor`
/// operation. Variables `{"videoID": <id>, "contentOffsetSeconds": <secs>,
/// "limit": <n>}` (or `"cursor"` instead of the offset, which the endpoint
/// rejects with `IntegrityCheckFailed` from non-browser clients — probed
/// 2026-11-28, see `vod_chat`), answered as `data.video.comments`. The
/// offset variant works unauthenticated; `limit` is advisory (the endpoint
/// answers with a window of up to ~60 comments anchored near the offset).
pub const VOD_COMMENTS_PERSISTED_HASH: &str =
    "b70a3591ff0f4e0313d126c6a1502d79a1c02baebb288227c582044aa76adf6a";

/// Builds the `extensions` object of a persisted-query request.
#[must_use]
pub fn persisted_extensions(sha256_hash: &str) -> serde_json::Value {
    serde_json::json!({ "persistedQuery": { "version": 1, "sha256Hash": sha256_hash } })
}

/// A GQL request body. A persisted-query request sets `extensions` and sends
/// no `query`; a plain request does the opposite (both are accepted
/// together, but only one is needed).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GqlRequest<'a> {
    pub operation_name: &'a str,
    pub variables: serde_json::Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub query: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extensions: Option<serde_json::Value>,
}

/// A GQL response body.
#[derive(Debug, Deserialize)]
pub struct GqlResponse {
    #[serde(default)]
    pub data: Option<GqlData>,
    #[serde(default)]
    pub errors: Vec<GqlError>,
}

impl GqlResponse {
    /// The first error message, if any.
    pub fn first_error(&self) -> Option<&str> {
        self.errors.first().map(|e| e.message.as_str())
    }
}

#[derive(Debug, Deserialize)]
pub struct GqlData {
    pub users: Option<Vec<Option<GqlUser>>>,
    #[serde(default, rename = "streamPlaybackAccessToken")]
    pub playback_token: Option<GqlPlaybackToken>,
    #[serde(default)]
    pub user: Option<GqlUser>,
    /// VOD token from the persisted `PlaybackAccessToken` query.
    #[serde(default, rename = "videoPlaybackAccessToken")]
    pub vod_playback_token: Option<GqlPlaybackToken>,
    /// Single VOD from the `video(id:)` lookup (`null` when deleted or the
    /// id is unknown).
    #[serde(default)]
    pub video: Option<GqlVideo>,
    /// Channels matching a [`SEARCH_QUERY`].
    #[serde(default, rename = "searchUsers")]
    pub search_users: Option<GqlEdges<GqlUser>>,
    /// Live streams matching a [`SEARCH_QUERY`].
    #[serde(default, rename = "searchStreams")]
    pub search_streams: Option<GqlEdges<GqlSearchStream>>,
}

/// A connection's nodes (`{ edges: [{ node }] }`); `null` nodes stay `None`.
#[derive(Debug, Clone, Deserialize)]
pub struct GqlEdges<T> {
    #[serde(default = "Vec::new")]
    pub edges: Vec<GqlEdge<T>>,
}

/// One edge of [`GqlEdges`].
#[derive(Debug, Clone, Deserialize)]
pub struct GqlEdge<T> {
    #[serde(default = "Option::default")]
    pub node: Option<T>,
}

/// A follower count (`followers { totalCount }`).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GqlCount {
    #[serde(default)]
    pub total_count: Option<i64>,
}

/// One live stream of a search.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GqlSearchStream {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub viewers_count: Option<i64>,
    /// UTC timestamp like `2026-11-20T06:38:51Z`.
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default, rename = "previewImageURL")]
    pub preview_image_url: Option<String>,
    #[serde(default)]
    pub game: Option<GqlGame>,
    #[serde(default)]
    pub broadcaster: Option<GqlUser>,
}

#[derive(Debug, Deserialize)]
pub struct GqlError {
    pub message: String,
}

/// One user from the `users` query (`null` when the login is unknown).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GqlUser {
    pub id: String,
    #[serde(default)]
    pub login: Option<String>,
    #[serde(default)]
    pub display_name: Option<String>,
    /// Requested by [`USERS_QUERY`] and [`USERS_META_QUERY`].
    #[serde(default, rename = "profileImageURL")]
    pub profile_image_url: Option<String>,
    /// Requested by [`USERS_META_QUERY`].
    #[serde(default, rename = "bannerImageURL")]
    pub banner_image_url: Option<String>,
    /// Requested by [`USERS_META_QUERY`].
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub stream: Option<GqlStream>,
    /// Saved broadcasts requested by [`VOD_LIST_QUERY`].
    #[serde(default)]
    pub videos: Option<GqlVideoConnection>,
    /// Requested by [`SEARCH_QUERY`].
    #[serde(default)]
    pub followers: Option<GqlCount>,
}

/// The channel's current stream, if any. `type` is `"live"` for a live
/// stream and `"rerun"` when replaying a past stream.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GqlStream {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub viewers_count: Option<i64>,
    /// UTC timestamp like `2026-11-20T06:38:51Z`.
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default, rename = "type")]
    pub stream_type: Option<String>,
    #[serde(default)]
    pub game: Option<GqlGame>,
    /// The VOD Twitch is recording of this stream (lib-5), when archiving
    /// is on.
    #[serde(default)]
    pub archive_video: Option<GqlArchiveVideo>,
}

/// The id of the VOD a live stream is being recorded into.
#[derive(Debug, Clone, Deserialize)]
pub struct GqlArchiveVideo {
    pub id: String,
}

/// The game or category a live stream is listed under.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GqlGame {
    #[serde(default)]
    pub display_name: Option<String>,
}

/// The playback access token: `value` is a short-lived JSON blob and
/// `signature` signs it; both are required query params of the usher
/// master playlist URL.
#[derive(Debug, Clone, Deserialize)]
pub struct GqlPlaybackToken {
    pub value: String,
    pub signature: String,
}

/// Relay-style connection of saved broadcasts (`user.videos`).
#[derive(Debug, Clone, Deserialize)]
pub struct GqlVideoConnection {
    #[serde(default)]
    pub edges: Vec<GqlVideoEdge>,
}

/// One entry of a video connection.
#[derive(Debug, Clone, Deserialize)]
pub struct GqlVideoEdge {
    #[serde(default)]
    pub node: Option<GqlVideo>,
}

/// A saved broadcast (VOD) as the web GQL reports it. `published_at` is a
/// UTC timestamp like `2026-11-14T10:03:52Z`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GqlVideo {
    pub id: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub length_seconds: Option<i64>,
    #[serde(default)]
    pub view_count: Option<i64>,
    #[serde(default, rename = "previewThumbnailURL")]
    pub preview_thumbnail_url: Option<String>,
    #[serde(default)]
    pub game: Option<GqlGame>,
    #[serde(default)]
    pub owner: Option<GqlVideoOwner>,
    /// VOD chat comments, requested by the `VideoCommentsByOffsetOrCursor`
    /// persisted query only (`None` everywhere else, and also for a VOD
    /// whose chat the endpoint refuses to page further).
    #[serde(default)]
    pub comments: Option<GqlCommentConnection>,
}

/// The channel that owns a VOD.
#[derive(Debug, Clone, Deserialize)]
pub struct GqlVideoOwner {
    #[serde(default)]
    pub login: Option<String>,
}

/// Relay connection of VOD chat comments (`video.comments`).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GqlCommentConnection {
    #[serde(default)]
    pub edges: Vec<GqlCommentEdge>,
    #[serde(default)]
    pub page_info: Option<GqlPageInfo>,
}

/// One entry of a comment connection. Twitch's own edge cursors are only
/// usable by the web client (see [`VOD_COMMENTS_PERSISTED_HASH`]), so they
/// are not even parsed.
#[derive(Debug, Clone, Deserialize)]
pub struct GqlCommentEdge {
    #[serde(default)]
    pub node: Option<GqlVideoComment>,
}

/// Pagination flags of a comment connection.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GqlPageInfo {
    #[serde(default)]
    pub has_next_page: bool,
}

/// One VOD chat comment as the web GQL reports it.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GqlVideoComment {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub commenter: Option<GqlUser>,
    #[serde(default)]
    pub content_offset_seconds: Option<i64>,
    #[serde(default)]
    pub message: Option<GqlVideoCommentMessage>,
}

/// The body of a VOD chat comment.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GqlVideoCommentMessage {
    #[serde(default)]
    pub fragments: Vec<GqlVideoCommentFragment>,
    #[serde(default)]
    pub user_badges: Vec<GqlCommentBadge>,
    #[serde(default)]
    pub user_color: Option<String>,
}

/// One fragment of a comment: plain `text`, or an `emote` fragment (whose
/// token is either in `emote.token` or, on newer shapes, in `text`).
#[derive(Debug, Clone, Deserialize)]
pub struct GqlVideoCommentFragment {
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub emote: Option<GqlVideoCommentEmote>,
}

/// An emote inside a comment fragment. `token` is only present on some
/// response shapes; when absent, the fragment's own `text` is the token.
/// `emote_id` (`emoteID`) is the plain numeric id to render; `id` is a
/// compound `"34;0;8"` position tag.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GqlVideoCommentEmote {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default, rename = "emoteID")]
    pub emote_id: Option<String>,
    #[serde(default)]
    pub token: Option<String>,
}

/// A badge on a VOD chat comment (`setID` is the badge set name).
#[derive(Debug, Clone, Deserialize)]
pub struct GqlCommentBadge {
    #[serde(default, rename = "setID")]
    pub set_id: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn request_without_extensions_omits_the_field() {
        let body = GqlRequest {
            operation_name: "Users",
            variables: json!({ "logins": ["x"] }),
            query: Some(USERS_QUERY),
            extensions: None,
        };
        let text = serde_json::to_string(&body).expect("the request serializes");
        let parsed: serde_json::Value = serde_json::from_str(&text).expect("valid json");
        assert!(
            parsed.get("extensions").is_none(),
            "extensions must be absent, got {parsed}"
        );
        assert_eq!(parsed["operationName"], "Users");
        assert_eq!(parsed["query"], USERS_QUERY);
    }

    #[test]
    fn persisted_request_sends_extensions_without_query() {
        let body = GqlRequest {
            operation_name: "PlaybackAccessToken",
            variables: json!({ "isVod": true, "vodID": "1" }),
            query: None,
            extensions: Some(persisted_extensions(VOD_TOKEN_PERSISTED_HASH)),
        };
        let text = serde_json::to_string(&body).expect("the request serializes");
        let parsed: serde_json::Value = serde_json::from_str(&text).expect("valid json");
        assert!(parsed.get("query").is_none(), "query must be absent");
        assert_eq!(parsed["extensions"]["persistedQuery"]["version"], 1);
        assert_eq!(
            parsed["extensions"]["persistedQuery"]["sha256Hash"],
            VOD_TOKEN_PERSISTED_HASH
        );
    }

    #[test]
    fn vod_list_response_deserializes() {
        let response: GqlResponse = serde_json::from_value(json!({
            "data": { "user": { "id": "9", "videos": { "edges": [
                { "node": { "id": "100", "title": "First stream",
                    "publishedAt": "2026-11-14T10:03:52Z", "lengthSeconds": 52775,
                    "viewCount": 6166564, "previewThumbnailURL": "https://thumb/{w}x{h}",
                    "game": { "displayName": "League of Legends" },
                    "owner": { "login": "caedrel" } } },
                { "node": null }
            ] } } }
        }))
        .expect("the canned response deserializes");
        let videos = response
            .data
            .expect("data")
            .user
            .expect("user")
            .videos
            .expect("videos");
        assert_eq!(videos.edges.len(), 2, "both edges are kept");
        let node = videos.edges[0].node.as_ref().expect("first node");
        assert_eq!(node.id, "100");
        assert_eq!(node.length_seconds, Some(52775));
        assert_eq!(node.view_count, Some(6166564));
        assert_eq!(
            node.game.as_ref().expect("game").display_name.as_deref(),
            Some("League of Legends")
        );
        assert_eq!(
            node.owner.as_ref().expect("owner").login.as_deref(),
            Some("caedrel")
        );
        assert!(videos.edges[1].node.is_none(), "null nodes stay null");
    }

    #[test]
    fn vod_token_and_video_deserialize() {
        let response: GqlResponse = serde_json::from_value(json!({
            "data": {
                "videoPlaybackAccessToken": { "value": "v", "signature": "s" },
                "video": { "id": "100", "title": "T", "publishedAt": "2026-11-14T10:03:52Z",
                    "lengthSeconds": 10, "owner": { "login": "caedrel" } }
            }
        }))
        .expect("the canned response deserializes");
        let data = response.data.expect("data");
        let token = data.vod_playback_token.expect("token");
        assert_eq!(token.value, "v");
        assert_eq!(token.signature, "s");
        let video = data.video.expect("video");
        assert_eq!(video.id, "100");
        assert_eq!(video.published_at.as_deref(), Some("2026-11-14T10:03:52Z"));
    }

    /// lib-3: the display-data fields parse from Twitch's spelling.
    #[test]
    fn users_meta_answer_parses() {
        let json = r#"{"data": {"users": [
            {"id": "12826", "login": "twitch", "displayName": "Twitch",
             "description": "About", "bannerImageURL": "https://b.example/x.png",
             "profileImageURL": "https://p.example/y.png"},
            null
        ]}}"#;
        let parsed: GqlResponse = serde_json::from_str(json).expect("parses");
        let users = parsed.data.and_then(|d| d.users).expect("users");
        let user = users[0].clone().expect("a user");
        assert_eq!(user.description.as_deref(), Some("About"));
        assert_eq!(
            user.banner_image_url.as_deref(),
            Some("https://b.example/x.png")
        );
        assert_eq!(
            user.profile_image_url.as_deref(),
            Some("https://p.example/y.png")
        );
        assert!(users[1].is_none());
        assert!(USERS_META_QUERY.contains("bannerImageURL"));
        assert!(
            !USERS_QUERY.contains("bannerImageURL"),
            "the live poll stays lean"
        );
    }
}
