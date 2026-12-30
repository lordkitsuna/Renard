//! Twitch source backed by the public web GraphQL API (see
//! [`twitch::gql`]).
//!
//! `resolve_channel` and the batched `live_status` work against the
//! unauthenticated GQL endpoint (the same public web Client-ID every
//! browser sends); `playback` for a live login fetches a playback access
//! token and the usher master playlist; `channel_items` is not implemented
//! yet.

use std::future::Future;
use std::time::{SystemTime, UNIX_EPOCH};

use url::Url;

use model::source::{ChannelMeta, ChannelRef, Item, LivePlayback, LiveStatus, Playback, Service};

use crate::error::SourceError;
use crate::source::{ChannelMetaSource, Source, VodInfoSource, VodListSource};
use crate::twitch::gql::GqlUser;
use crate::twitch::gql::{
    BATCH_SIZE, GqlPlaybackToken, GqlRequest, GqlResponse, PLAYBACK_QUERY, USERS_META_QUERY,
    USERS_QUERY, WEB_CLIENT_ID,
};

use crate::twitch::status::{parse_utc_z, status_of};
use crate::twitch::usher::{USHER_USER_AGENT, parse_master};
/// The [`SourceError::Unavailable`] reason when Twitch refuses a session
/// token (expired, revoked or not a token).
pub const SESSION_REJECTED: &str = "twitch session rejected";

pub mod assets;
pub mod chat;
mod gql;
pub mod oauth;
mod redirect;
pub mod search;
mod status;
mod usher;
pub mod vod;
pub mod vod_chat;

/// A `Source` for Twitch, talking to the public web GQL endpoint.
pub struct TwitchSource {
    http: reqwest::Client,
    base_url: Url,
    usher_url: Url,
}

impl TwitchSource {
    /// Builds a source against the public web endpoint (`gql.twitch.tv`).
    ///
    /// # Panics
    /// Panics if the hardcoded endpoint URL is not a valid `Url`.
    pub fn web() -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(10))
            .read_timeout(std::time::Duration::from_secs(30))
            .redirect(redirect::twitch_redirect_policy())
            .build()
            .expect("the client builder is valid");
        Self::new(
            http,
            Url::parse("https://gql.twitch.tv/gql").expect("a valid url"),
        )
    }

    /// Builds a source against an arbitrary GQL endpoint (tests point this
    /// at a local stub).
    ///
    /// # Panics
    /// Panics if the hardcoded usher base URL is not a valid `Url`.
    pub fn new(http: reqwest::Client, base_url: Url) -> Self {
        Self {
            http,
            base_url,
            usher_url: Url::parse("https://usher.ttvnw.net/api/channel/hls/").expect("a valid url"),
        }
    }

    /// The Twitch login of the session token `token` (the web `auth-token`
    /// cookie), or `None` when Twitch refuses it.
    ///
    /// # Errors
    /// [`SourceError::Throttled`] on 429, [`SourceError::Other`] when
    /// Twitch cannot be reached or answers something unreadable.
    pub async fn session_login(&self, token: &str) -> Result<Option<String>, SourceError> {
        let body = serde_json::json!({ "query": "query { currentUser { login } }" }).to_string();
        let response = self
            .http
            .post(self.base_url.as_str())
            .header("Client-ID", WEB_CLIENT_ID)
            .header("Content-Type", "application/json")
            .header("Authorization", format!("OAuth {token}"))
            .body(body)
            .send()
            .await
            .map_err(|_| SourceError::Other("twitch gql request failed".into()))?;
        let status = response.status().as_u16();
        if status == 429 {
            return Err(SourceError::Throttled);
        }
        if matches!(status, 401 | 403) {
            return Ok(None);
        }
        if !response.status().is_success() {
            return Err(SourceError::Other(format!("twitch gql http {status}")));
        }
        let value: serde_json::Value = response
            .json()
            .await
            .map_err(|_| SourceError::Other("bad twitch gql json".into()))?;
        Ok(value
            .pointer("/data/currentUser/login")
            .and_then(serde_json::Value::as_str)
            .filter(|login| !login.is_empty())
            .map(str::to_owned))
    }

    /// Points the usher master-playlist fetch at another base (tests point
    /// this at a local stub).
    #[must_use]
    pub fn with_usher_base(mut self, usher_url: Url) -> Self {
        self.usher_url = usher_url;
        self
    }

    /// Sends one GQL request and maps transport errors onto [`SourceError`]
    /// (429 -> [`SourceError::Throttled`], failures ->
    /// [`SourceError::Other`]). GQL-level errors come back inside the body.
    /// `query` is the GraphQL document; persisted-query requests pass `None`
    /// there and the `extensions` object instead.
    async fn gql(
        &self,
        operation_name: &str,
        variables: serde_json::Value,
        query: Option<&str>,
        extensions: Option<serde_json::Value>,
    ) -> Result<GqlResponse, SourceError> {
        self.gql_as(operation_name, variables, (query, extensions), None)
            .await
    }

    /// [`Self::gql`] made as the Twitch account of the session token
    /// `auth` (`Authorization: OAuth <token>`), when given. A refused token
    /// (HTTP 401/403) is [`SourceError::Unavailable`] with the reason
    /// [`SESSION_REJECTED`].
    async fn gql_as(
        &self,
        operation_name: &str,
        variables: serde_json::Value,
        (query, extensions): (Option<&str>, Option<serde_json::Value>),
        auth: Option<&str>,
    ) -> Result<GqlResponse, SourceError> {
        let body = GqlRequest {
            operation_name,
            variables,
            query,
            extensions,
        };
        let body = serde_json::to_string(&body).expect("the gql request serializes");
        let mut request = self
            .http
            .post(self.base_url.as_str())
            .header("Client-ID", WEB_CLIENT_ID)
            .header("Content-Type", "application/json");
        if let Some(token) = auth {
            request = request.header("Authorization", format!("OAuth {token}"));
        }
        let response = match request.body(body).send().await {
            Ok(response) => response,
            Err(_) => return Err(SourceError::Other("twitch gql request failed".into())),
        };
        let status = response.status();
        if status.as_u16() == 429 {
            return Err(SourceError::Throttled);
        }
        if auth.is_some() && matches!(status.as_u16(), 401 | 403) {
            return Err(SourceError::Unavailable {
                reason: SESSION_REJECTED.to_owned(),
            });
        }
        if !status.is_success() {
            return Err(SourceError::Other(format!("twitch gql http {status}")));
        }
        let text = response
            .text()
            .await
            .map_err(|_| SourceError::Other("twitch gql body unreadable".into()))?;
        let parsed: GqlResponse = serde_json::from_str(&text)
            .map_err(|_| SourceError::Other("bad twitch gql json".into()))?;
        if let Some(message) = parsed.first_error() {
            return Err(SourceError::Other(message.to_owned()));
        }
        Ok(parsed)
    }

    /// Sends one GQL `users` request and maps the transport errors onto
    /// [`SourceError`] (429 -> [`SourceError::Throttled`], 5xx and timeouts
    /// -> [`SourceError::Other`]).
    async fn users(&self, logins: &[&str]) -> Result<Vec<Option<GqlUser>>, SourceError> {
        let parsed = self
            .gql(
                "Users",
                serde_json::json!({ "logins": logins }),
                Some(USERS_QUERY),
                None,
            )
            .await?;
        Ok(parsed.data.and_then(|d| d.users).unwrap_or_default())
    }

    /// The display data of the users `logins` (lib-3), `None` for unknown
    /// logins, in request order.
    async fn users_meta(&self, logins: &[&str]) -> Result<Vec<Option<GqlUser>>, SourceError> {
        let parsed = self
            .gql(
                "UsersMeta",
                serde_json::json!({ "logins": logins }),
                Some(USERS_META_QUERY),
                None,
            )
            .await?;
        Ok(parsed.data.and_then(|d| d.users).unwrap_or_default())
    }

    /// Live playback for the channel `login`: the GQL playback access token
    /// and stream metadata, then the usher master playlist fetched with it.
    /// Unknown logins give [`SourceError::NotFound`]; a channel that exists
    /// but does not currently stream gives
    /// [`SourceError::Unavailable`] with reason "channel is offline".
    pub async fn playback(&self, login: &str) -> Result<LivePlayback, SourceError> {
        self.playback_as(login, None).await
    }

    /// [`Self::playback`] requested as the Twitch account of the session
    /// token `auth` (ad-free for its Turbo or channel subscriptions). The
    /// playlists are bound to that account: never share them.
    ///
    /// # Errors
    /// Like [`Self::playback`]; a refused token is
    /// [`SourceError::Unavailable`] with the reason [`SESSION_REJECTED`].
    pub async fn playback_as(
        &self,
        login: &str,
        auth: Option<&str>,
    ) -> Result<LivePlayback, SourceError> {
        // The login becomes a path segment of the usher URL that carries the
        // (possibly account-bound) playback token: anything but a plain
        // login could point that URL at another host or path.
        if !is_login(login) {
            return Err(SourceError::NotFound);
        }
        let parsed = self
            .gql_as(
                "PlaybackAccessToken",
                serde_json::json!({ "name": login }),
                (Some(PLAYBACK_QUERY), None),
                auth,
            )
            .await?;
        let data = parsed
            .data
            .ok_or_else(|| SourceError::Other("twitch playback response has no data".to_owned()))?;
        let Some(user) = data.user else {
            return Err(SourceError::NotFound);
        };
        let login = user
            .login
            .clone()
            .filter(|returned| is_login(returned))
            .unwrap_or_else(|| login.to_owned());
        let Some(stream) = user.stream.as_ref() else {
            return Err(SourceError::Unavailable {
                reason: "channel is offline".to_owned(),
            });
        };
        if stream.stream_type.as_deref() != Some("live") {
            return Err(SourceError::Unavailable {
                reason: "channel is offline".to_owned(),
            });
        }
        let Some(token) = data.playback_token else {
            return Err(SourceError::Unavailable {
                reason: "channel is offline".to_owned(),
            });
        };
        let master_url = self.usher_master_url(&login, &token)?;
        let master = self.fetch_manifest(&master_url).await?;
        let variants = parse_master(&master, &master_url);
        Ok(LivePlayback {
            channel_id: user.id,
            login,
            channel_name: user.display_name,
            title: stream.title.clone(),
            game: stream
                .game
                .as_ref()
                .and_then(|game| game.display_name.clone()),
            viewers: stream.viewers_count,
            started_ms: stream.created_at.as_deref().and_then(parse_utc_z),
            master_url,
            master,
            variants,
        })
    }

    /// The usher master-playlist URL for `login` with `token` and the usual
    /// web-player parameters.
    fn usher_master_url(
        &self,
        login: &str,
        token: &GqlPlaybackToken,
    ) -> Result<String, SourceError> {
        let random = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .subsec_nanos()
            % 10_000;
        let mut url = self
            .usher_url
            .join(&format!("{login}.m3u8"))
            .map_err(|_| SourceError::Other("bad usher url".to_owned()))?;
        url.query_pairs_mut()
            .append_pair("allow_source", "true")
            .append_pair("allow_audio_only", "true")
            .append_pair("allow_spectre", "true")
            .append_pair("fast_bread", "true")
            .append_pair("player_backend", "html5")
            .append_pair("player_version", "1.46.0")
            .append_pair("supported_codecs", "avc1.4d001f,avc1.640028,mp4a.40.2")
            .append_pair("p", &random.to_string())
            .append_pair("sig", &token.signature)
            .append_pair("token", &token.value);
        Ok(url.to_string())
    }

    /// Fetches an HLS manifest (master or variant playlist) and returns its
    /// text. Only playlists are accepted: Twitch labels some of its past
    /// broadcasts' playlists as plain bytes, so the text is checked too.
    pub async fn fetch_manifest(&self, url: &str) -> Result<String, SourceError> {
        let response = match self
            .http
            .get(url)
            .header("User-Agent", USHER_USER_AGENT)
            .send()
            .await
        {
            Ok(response) => response,
            Err(_) => return Err(SourceError::Other("twitch playlist request failed".into())),
        };
        let status = response.status();
        if status.as_u16() == 429 {
            return Err(SourceError::Throttled);
        }
        if status.as_u16() == 404 {
            return Err(SourceError::NotFound);
        }
        if !status.is_success() {
            return Err(SourceError::Other(format!("twitch playlist http {status}")));
        }
        let not_a_playlist = || SourceError::Other("twitch response is not a playlist".to_owned());
        let may_be_playlist = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| {
                value.contains("mpegurl")
                    || value.starts_with("text/")
                    || value == "binary/octet-stream"
            });
        if !may_be_playlist {
            return Err(not_a_playlist());
        }
        let text = response
            .text()
            .await
            .map_err(|_| SourceError::Other("twitch playlist body unreadable".into()))?;
        if text.starts_with("#EXTM3U") {
            Ok(text)
        } else {
            Err(not_a_playlist())
        }
    }

    /// Resolves many channel inputs (logins, `@handles` or `twitch.tv`
    /// URLs) at once: each input is parsed with [`parse_login`] (invalid
    /// inputs are reported as unresolved without any HTTP request), the
    /// unique logins are looked up in batches of [`BATCH_SIZE`], and the
    /// results are returned in input order.
    pub async fn resolve_logins(
        &self,
        inputs: &[String],
    ) -> Result<Vec<(String, Option<ChannelRef>)>, SourceError> {
        let parsed: Vec<Option<String>> = inputs.iter().map(|i| parse_login(i)).collect();
        let mut unique: Vec<String> = Vec::new();
        for login in parsed.iter().flatten() {
            if !unique.iter().any(|u| u == login) {
                unique.push(login.clone());
            }
        }
        let mut resolved: Vec<Option<GqlUser>> = Vec::with_capacity(unique.len());
        for chunk in unique.chunks(BATCH_SIZE) {
            let logins: Vec<&str> = chunk.iter().map(String::as_str).collect();
            resolved.extend(self.users(&logins).await?);
        }
        Ok(inputs
            .iter()
            .enumerate()
            .map(|(i, input)| {
                let user = parsed[i]
                    .as_deref()
                    .and_then(|login| {
                        unique
                            .iter()
                            .position(|u| u == login)
                            .and_then(|p| resolved.get(p).cloned())
                            .flatten()
                    })
                    .map(|user| ChannelRef {
                        service: Service::Twitch,
                        id: user.id,
                        login_or_handle: parsed[i].clone(),
                        name: user.display_name,
                    });
                (input.clone(), user)
            })
            .collect())
    }
}

/// A Twitch user's display data; empty strings count as missing.
fn meta_of(user: GqlUser) -> ChannelMeta {
    let present = |value: Option<String>| value.filter(|text| !text.trim().is_empty());
    ChannelMeta {
        channel_id: user.id,
        name: present(user.display_name),
        handle: present(user.login),
        avatar_url: present(user.profile_image_url),
        banner_url: present(user.banner_image_url),
        description: present(user.description),
    }
}

impl VodInfoSource for TwitchSource {
    fn vod_info(
        &self,
        vod_id: &str,
    ) -> impl Future<Output = Result<crate::VodItem, SourceError>> + Send {
        let vod_id = vod_id.to_owned();
        async move { TwitchSource::vod_info(self, &vod_id).await }
    }
}

impl VodListSource for TwitchSource {
    fn recent_vods(
        &self,
        login: &str,
    ) -> impl Future<Output = Result<Vec<crate::VodItem>, SourceError>> + Send {
        let login = login.to_owned();
        async move { Ok(TwitchSource::list_vods(self, &login, None).await?.items) }
    }
}

impl ChannelMetaSource for TwitchSource {
    fn channel_meta(
        &self,
        channels: &[ChannelRef],
    ) -> impl Future<Output = Result<Vec<ChannelMeta>, SourceError>> + Send {
        let channels = channels.to_owned();
        async move {
            let mut out = Vec::with_capacity(channels.len());
            for chunk in channels.chunks(BATCH_SIZE) {
                let logins: Vec<&str> = chunk
                    .iter()
                    .map(|c| c.login_or_handle.as_deref().unwrap_or(""))
                    .collect();
                let users = self.users_meta(&logins).await?;
                out.extend(users.into_iter().flatten().map(meta_of));
            }
            Ok(out)
        }
    }
}

impl Source for TwitchSource {
    fn service(&self) -> Service {
        Service::Twitch
    }

    fn resolve_channel(
        &self,
        input: &str,
    ) -> impl Future<Output = Result<ChannelRef, SourceError>> + Send {
        let input = input.to_owned();
        async move {
            let Some(login) = parse_login(&input) else {
                return Err(SourceError::NotFound);
            };
            let users = self.users(std::slice::from_ref(&login.as_str())).await?;
            let Some(user) = users.into_iter().next().flatten() else {
                return Err(SourceError::NotFound);
            };
            Ok(ChannelRef {
                service: Service::Twitch,
                id: user.id,
                login_or_handle: Some(login),
                name: user.display_name,
            })
        }
    }

    async fn channel_items(&self, _channel: &ChannelRef) -> Result<Vec<Item>, SourceError> {
        Err(SourceError::Unavailable {
            reason: "not implemented yet".to_owned(),
        })
    }

    fn live_status(
        &self,
        channels: &[ChannelRef],
    ) -> impl Future<Output = Result<Vec<LiveStatus>, SourceError>> + Send {
        let channels = channels.to_owned();
        async move {
            let mut out = Vec::with_capacity(channels.len());
            for chunk in channels.chunks(BATCH_SIZE) {
                let logins: Vec<&str> = chunk
                    .iter()
                    .map(|c| c.login_or_handle.as_deref().unwrap_or(""))
                    .collect();
                let users = self.users(&logins).await?;
                for (i, channel) in chunk.iter().enumerate() {
                    let user = users.get(i).cloned().flatten();
                    out.push(status_of(channel, user));
                }
            }
            Ok(out)
        }
    }

    async fn playback(&self, _item: &Item) -> Result<Playback, SourceError> {
        Err(SourceError::Unavailable {
            reason: "not implemented yet".to_owned(),
        })
    }
}

/// Whether `login` is a plain Twitch login (`[a-z0-9_]{1,25}`), the only
/// text the usher URL takes as its path segment.
fn is_login(login: &str) -> bool {
    (1..=25).contains(&login.len())
        && login
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

/// Extracts a Twitch login from a bare login, an `@handle` or a
/// `twitch.tv/<login>` URL. Returns `None` when the input is not a
/// 4-25 char `[a-z0-9_]` login.
fn parse_login(input: &str) -> Option<String> {
    let raw = if input.starts_with("http://") || input.starts_with("https://") {
        let url = Url::parse(input).ok()?;
        url.path_segments()?.next()?.to_owned()
    } else {
        input.strip_prefix('@').unwrap_or(input).to_owned()
    };
    let login = raw.to_lowercase();
    let valid = (4..=25).contains(&login.len())
        && login
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    valid.then_some(login)
}

#[cfg(test)]
mod tests;
