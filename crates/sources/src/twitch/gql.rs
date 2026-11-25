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

/// The GQL query used to look up users by login. Unknown logins come back as
/// `null` entries in `users`, so one request answers a whole batch.
pub const USERS_QUERY: &str = "query Users($logins: [String!]) { users(logins: $logins) { id \
     login displayName profileImageURL(width: 300) stream { id title viewersCount createdAt \
     type } } }";

/// How many channels go into one GQL batch request (the endpoint accepts
/// more, but 100 keeps requests small and matches the live-status cadence).
pub const BATCH_SIZE: usize = 100;

/// The GQL query for live playback: the short-lived playback access token
/// (a `value`/`signature` pair the usher playlist endpoint requires) plus
/// the channel's current stream metadata in the same request. A channel that
/// is offline comes back with `streamPlaybackAccessToken` and `stream` both
/// `null`; an unknown login with `user` itself `null`.
pub const PLAYBACK_QUERY: &str = "query PlaybackAccessToken($name: String!) { \
     streamPlaybackAccessToken(channelName: $name, platform: \"web\") { value signature } \
     user(login: $name) { id login displayName stream { id title viewersCount createdAt \
     type game { displayName } } } }";

/// A GQL request body.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GqlRequest<'a> {
    pub operation_name: &'a str,
    pub variables: serde_json::Value,
    pub query: &'a str,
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
    #[serde(default)]
    pub stream: Option<GqlStream>,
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
