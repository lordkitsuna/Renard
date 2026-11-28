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

use model::source::{ChannelRef, Item, LivePlayback, LiveStatus, LiveVariant, Playback, Service};

use crate::error::SourceError;
use crate::source::Source;
use crate::twitch::gql::GqlUser;
use crate::twitch::gql::{
    BATCH_SIZE, GqlPlaybackToken, GqlRequest, GqlResponse, PLAYBACK_QUERY, USERS_QUERY,
    WEB_CLIENT_ID,
};

pub mod assets;
pub mod chat;
mod gql;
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
        let body = GqlRequest {
            operation_name,
            variables,
            query,
            extensions,
        };
        let body = serde_json::to_string(&body).expect("the gql request serializes");
        let response = match self
            .http
            .post(self.base_url.as_str())
            .header("Client-ID", WEB_CLIENT_ID)
            .header("Content-Type", "application/json")
            .body(body)
            .send()
            .await
        {
            Ok(response) => response,
            Err(_) => return Err(SourceError::Other("twitch gql request failed".into())),
        };
        let status = response.status();
        if status.as_u16() == 429 {
            return Err(SourceError::Throttled);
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

    /// Live playback for the channel `login`: the GQL playback access token
    /// and stream metadata, then the usher master playlist fetched with it.
    /// Unknown logins give [`SourceError::NotFound`]; a channel that exists
    /// but does not currently stream gives
    /// [`SourceError::Unavailable`] with reason "channel is offline".
    pub async fn playback(&self, login: &str) -> Result<LivePlayback, SourceError> {
        let parsed = self
            .gql(
                "PlaybackAccessToken",
                serde_json::json!({ "name": login }),
                Some(PLAYBACK_QUERY),
                None,
            )
            .await?;
        let data = parsed
            .data
            .ok_or_else(|| SourceError::Other("twitch playback response has no data".to_owned()))?;
        let Some(user) = data.user else {
            return Err(SourceError::NotFound);
        };
        let login = user.login.clone().unwrap_or_else(|| login.to_owned());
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
    /// text. Only playlist-shaped responses are accepted.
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
        let is_playlist = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.contains("mpegurl") || value.starts_with("text/"));
        if !is_playlist {
            return Err(SourceError::Other(
                "twitch response is not a playlist".to_owned(),
            ));
        }
        response
            .text()
            .await
            .map_err(|_| SourceError::Other("twitch playlist body unreadable".into()))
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

/// Builds the [`LiveStatus`] for one channel from its GQL user (and stream).
/// The user agent the usher playlist fetches send: twitch serves the web
/// variant lineup to browser agents.
const USHER_USER_AGENT: &str =
    "Mozilla/5.0 (X11; Linux x86_64; rv:132.0) Gecko/20100101 Firefox/132.0";

/// Parses the `#EXT-X-STREAM-INF` variants of a live master playlist. The
/// URL line following a `#EXT-X-STREAM-INF` line is the variant; relative
/// URLs resolve against `base`, unresolvable lines are skipped.
fn parse_master(text: &str, base: &str) -> Vec<LiveVariant> {
    let Ok(base) = Url::parse(base) else {
        return Vec::new();
    };
    let mut variants: Vec<LiveVariant> = Vec::new();
    let mut pending: Option<LiveVariant> = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(attributes) = trimmed.strip_prefix("#EXT-X-STREAM-INF:") {
            pending = Some(master_variant(attributes));
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some(mut variant) = pending.take() else {
            continue;
        };
        let Ok(resolved) = base.join(trimmed) else {
            continue;
        };
        variant.url = resolved.to_string();
        variant.label = variant_label(&resolved, &variant, variants.len() + 1);
        variants.push(variant);
    }
    variants
}

/// The variant fields stated by a `#EXT-X-STREAM-INF` attribute list.
fn master_variant(attributes: &str) -> LiveVariant {
    let mut variant = LiveVariant::default();
    for (key, value) in stream_inf_attributes(attributes) {
        match key.as_str() {
            "BANDWIDTH" => variant.bandwidth = value.parse().unwrap_or(0),
            "FRAME-RATE" => variant.frame_rate = value.parse().unwrap_or(0.0),
            "RESOLUTION" => {
                let (width, height) = value.split_once('x').unwrap_or(("0", "0"));
                variant.width = width.parse().unwrap_or(0);
                variant.height = height.parse().unwrap_or(0);
            }
            _ => {}
        }
    }
    variant.audio_only = variant.height == 0;
    variant
}

/// Splits a `#EXT-X-STREAM-INF` attribute list on commas that are outside
/// quoted values, upper-casing the keys and unquoting the values.
fn stream_inf_attributes(attributes: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for c in attributes.chars() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => {
                out.push(attribute_pair(&current));
                current.clear();
            }
            _ => current.push(c),
        }
    }
    if !current.trim().is_empty() {
        out.push(attribute_pair(&current));
    }
    out.into_iter().filter(|(key, _)| !key.is_empty()).collect()
}

/// Splits one `KEY=VALUE` attribute.
fn attribute_pair(pair: &str) -> (String, String) {
    let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
    (
        key.trim().to_ascii_uppercase(),
        value.trim().trim_matches('"').to_owned(),
    )
}

/// The selector label for a variant: the `quality` query param of the
/// usher URL ("1080p60", "audio_only"), else "audio" for audio-only
/// variants, else "v{n}" by position.
fn variant_label(url: &Url, variant: &LiveVariant, position: usize) -> String {
    let quality = url
        .query_pairs()
        .find(|(key, _)| key == "quality")
        .map(|(_, value)| value.trim().to_ascii_lowercase())
        .unwrap_or_default();
    let sanitized: String = quality
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        .collect();
    if !sanitized.is_empty() {
        return sanitized;
    }
    if variant.audio_only {
        "audio".to_owned()
    } else {
        format!("v{position}")
    }
}

fn status_of(channel: &ChannelRef, user: Option<GqlUser>) -> LiveStatus {
    let Some(stream) = user.and_then(|u| u.stream) else {
        return LiveStatus {
            channel_id: channel.id.clone(),
            ..Default::default()
        };
    };
    let live = stream.stream_type.as_deref() == Some("live");
    LiveStatus {
        channel_id: channel.id.clone(),
        live,
        title: live.then(|| stream.title.clone()).flatten(),
        viewers: live.then_some(stream.viewers_count).flatten(),
        started_ms: live
            .then(|| stream.created_at.as_deref().and_then(parse_utc_z))
            .flatten(),
    }
}

/// Parses a fixed UTC timestamp like `2026-11-20T06:38:51Z` into
/// milliseconds since epoch.
fn parse_utc_z(value: &str) -> Option<i64> {
    let b = value.as_bytes();
    if b.len() != 20
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
        || b[19] != b'Z'
    {
        return None;
    }
    let num = |start: usize, len: usize| -> Option<i64> {
        let mut n = 0_i64;
        for c in &b[start..start + len] {
            let d = c.wrapping_sub(b'0') as i64;
            if !(0..=9).contains(&d) {
                return None;
            }
            n = n * 10 + d;
        }
        Some(n)
    };
    let year = num(0, 4)?;
    let month = num(5, 2)?;
    let day = num(8, 2)?;
    let hour = num(11, 2)?;
    let minute = num(14, 2)?;
    let second = num(17, 2)?;
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return None;
    }
    let days = days_from_civil(year, month, day);
    Some((days * 86_400 + hour * 3_600 + minute * 60 + second) * 1_000)
}

/// Days between the civil date and 1970-01-01 (the standard
/// `days_from_civil` algorithm).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let day_of_year = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::net::SocketAddr;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use serde_json::json;

    use super::*;

    /// A minimal local GQL stub: replies with canned responses in order and
    /// counts the requests it received.
    pub(super) struct Stub {
        addr: SocketAddr,
        requests: Arc<AtomicUsize>,
        canned: Arc<Mutex<VecDeque<(u16, String, String)>>>,
    }

    impl Stub {
        pub(super) async fn start() -> Self {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let requests = Arc::new(AtomicUsize::new(0));
            let canned = Arc::new(Mutex::new(VecDeque::new()));
            tokio::spawn(serve_loop(
                listener,
                Arc::clone(&requests),
                Arc::clone(&canned),
            ));
            Self {
                addr,
                requests,
                canned,
            }
        }

        pub(super) fn push(&self, status: u16, body: &str) {
            self.push_ct(status, body, "application/json");
        }

        pub(super) fn push_ct(&self, status: u16, body: &str, content_type: &str) {
            self.canned.lock().unwrap().push_back((
                status,
                body.to_owned(),
                content_type.to_owned(),
            ));
        }

        pub(super) fn url(&self) -> Url {
            Url::parse(&format!("http://{}/gql", self.addr)).unwrap()
        }

        pub(super) fn hls_url(&self) -> Url {
            Url::parse(&format!("http://{}/api/channel/hls/", self.addr)).unwrap()
        }

        pub(super) fn request_count(&self) -> usize {
            self.requests.load(Ordering::SeqCst)
        }

        pub(super) fn source(&self) -> TwitchSource {
            TwitchSource::new(reqwest::Client::new(), self.url())
        }

        pub(super) fn playback_source(&self) -> TwitchSource {
            self.source().with_usher_base(self.hls_url())
        }
    }

    async fn serve_loop(
        listener: tokio::net::TcpListener,
        requests: Arc<AtomicUsize>,
        canned: Arc<Mutex<VecDeque<(u16, String, String)>>>,
    ) {
        loop {
            let Ok((socket, _)) = listener.accept().await else {
                return;
            };
            let requests = Arc::clone(&requests);
            let canned = Arc::clone(&canned);
            tokio::spawn(async move {
                let _ = serve_one(socket, &requests, &canned).await;
            });
        }
    }

    async fn serve_one(
        socket: tokio::net::TcpStream,
        requests: &AtomicUsize,
        canned: &Mutex<VecDeque<(u16, String, String)>>,
    ) -> std::io::Result<()> {
        use tokio::io::AsyncWriteExt;
        let mut socket = socket;
        requests.fetch_add(1, Ordering::SeqCst);
        drain_request(&mut socket).await?;
        let (status, body, content_type) = canned.lock().unwrap().pop_front().unwrap_or((
            500,
            json!({ "errors": [] }).to_string(),
            "application/json".to_owned(),
        ));
        let reason = match status {
            200 => "OK",
            429 => "Too Many Requests",
            _ => "Internal Server Error",
        };
        let response = format!(
            "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        socket.write_all(response.as_bytes()).await?;
        socket.shutdown().await
    }

    /// Reads and discards one HTTP request (head plus the Content-Length
    /// body) so the client's request is fully consumed.
    async fn drain_request(socket: &mut tokio::net::TcpStream) -> std::io::Result<()> {
        use tokio::io::AsyncReadExt;
        let mut buf: Vec<u8> = Vec::new();
        let mut tmp = [0u8; 4096];
        loop {
            if let Some(head_end) = head_end(&buf) {
                let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
                if buf.len() >= head_end + content_length(&head) {
                    return Ok(());
                }
            } else if buf.len() > 100_000 {
                return Ok(());
            }
            let n = socket.read(&mut tmp).await?;
            if n == 0 {
                return Ok(());
            }
            buf.extend_from_slice(&tmp[..n]);
        }
    }

    fn head_end(buf: &[u8]) -> Option<usize> {
        buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4)
    }

    fn content_length(head: &str) -> usize {
        head.lines()
            .find_map(|line| {
                line.strip_prefix("Content-Length: ")
                    .and_then(|v| v.trim().parse().ok())
            })
            .unwrap_or(0)
    }

    fn user_body(login: &str, id: &str, stream: serde_json::Value) -> serde_json::Value {
        json!({
            "id": id,
            "login": login,
            "displayName": login,
            "stream": stream,
        })
    }

    fn gql_body(users: Vec<serde_json::Value>) -> String {
        json!({ "data": { "users": users }, "errors": [] }).to_string()
    }

    const LIVE_STREAM: &str = r#"{"id": "1", "title": "T", "viewersCount": 42, "createdAt": "2026-11-20T06:38:51Z", "type": "live"}"#;
    const RERUN_STREAM: &str = r#"{"id": "2", "title": "R", "viewersCount": 1, "createdAt": "2026-11-20T06:00:00Z", "type": "rerun"}"#;

    fn ref_ch(id: &str, login: &str) -> ChannelRef {
        ChannelRef {
            service: Service::Twitch,
            id: id.to_owned(),
            login_or_handle: Some(login.to_owned()),
            name: None,
        }
    }

    #[tokio::test]
    async fn resolves_by_login() {
        let stub = Stub::start().await;
        stub.push(
            200,
            &gql_body(vec![user_body("somechan", "123", json!(null))]),
        );
        let source = stub.source();
        let channel = source.resolve_channel("somechan").await.unwrap();
        assert_eq!(channel.id, "123");
        assert_eq!(channel.login_or_handle.as_deref(), Some("somechan"));
    }

    #[tokio::test]
    async fn resolves_by_url_case_insensitive() {
        let stub = Stub::start().await;
        stub.push(
            200,
            &gql_body(vec![user_body("somechan", "123", json!(null))]),
        );
        let source = stub.source();
        let channel = source
            .resolve_channel("https://www.twitch.tv/SomeChan/videos")
            .await
            .unwrap();
        assert_eq!(channel.id, "123");
        assert_eq!(channel.login_or_handle.as_deref(), Some("somechan"));
    }

    #[tokio::test]
    async fn rejects_invalid_logins_without_http() {
        let stub = Stub::start().await;
        let source = stub.source();
        for input in ["ab", "a", "way_too_long_login_name_here"] {
            assert!(matches!(
                source.resolve_channel(input).await,
                Err(SourceError::NotFound)
            ));
        }
        assert_eq!(stub.request_count(), 0);
    }

    #[tokio::test]
    async fn unknown_login_is_not_found() {
        let stub = Stub::start().await;
        stub.push(200, &gql_body(vec![json!(null)]));
        let source = stub.source();
        assert!(matches!(
            source.resolve_channel("somechan").await,
            Err(SourceError::NotFound)
        ));
    }

    #[tokio::test]
    async fn live_status_reports_live_offline_and_rerun() {
        let stub = Stub::start().await;
        stub.push(
            200,
            &gql_body(vec![
                user_body("livech", "10", serde_json::from_str(LIVE_STREAM).unwrap()),
                json!(null),
                user_body("rerun", "12", serde_json::from_str(RERUN_STREAM).unwrap()),
            ]),
        );
        let source = stub.source();
        let channels = vec![
            ref_ch("10", "livech"),
            ref_ch("11", "offch"),
            ref_ch("12", "rerun"),
        ];
        let statuses = source.live_status(&channels).await.unwrap();
        assert_eq!(statuses.len(), 3);
        let live = &statuses[0];
        assert!(live.live);
        assert_eq!(live.title.as_deref(), Some("T"));
        assert_eq!(live.viewers, Some(42));
        assert_eq!(live.started_ms, Some(1_795_156_731_000));
        assert!(!statuses[1].live);
        assert!(statuses[1].title.is_none());
        assert!(!statuses[2].live);
    }

    #[tokio::test]
    async fn live_status_batches_in_groups_of_100() {
        let stub = Stub::start().await;
        for n in [100, 50] {
            let users: Vec<serde_json::Value> = (0..n).map(|_| json!(null)).collect();
            stub.push(200, &gql_body(users));
        }
        let source = stub.source();
        let channels: Vec<ChannelRef> = (0..150)
            .map(|i| ref_ch(&format!("id{i}"), &format!("chan{i:04}")))
            .collect();
        let statuses = source.live_status(&channels).await.unwrap();
        assert_eq!(statuses.len(), 150);
        assert_eq!(stub.request_count(), 2);
    }

    #[tokio::test]
    async fn http_429_is_throttled() {
        let stub = Stub::start().await;
        stub.push(429, "{}");
        let source = stub.source();
        assert!(matches!(
            source.resolve_channel("somechan").await,
            Err(SourceError::Throttled)
        ));
    }

    #[tokio::test]
    async fn gql_errors_array_is_other() {
        let stub = Stub::start().await;
        stub.push(
            200,
            &json!({ "data": null, "errors": [{ "message": "boom" }] }).to_string(),
        );
        let source = stub.source();
        let err = source.resolve_channel("somechan").await.unwrap_err();
        assert!(matches!(&err, SourceError::Other(msg) if msg == "boom"));
    }

    #[tokio::test]
    async fn resolve_logins_batches_and_keeps_input_order() {
        let stub = Stub::start().await;
        let mut first = Vec::new();
        for i in 0..100 {
            first.push(user_body(
                &format!("chan{i:04}"),
                &format!("{i}"),
                json!(null),
            ));
        }
        stub.push(200, &gql_body(first));
        let mut second = Vec::new();
        for i in 100..108 {
            second.push(user_body(
                &format!("chan{i:04}"),
                &format!("{i}"),
                json!(null),
            ));
        }
        stub.push(200, &gql_body(second));
        let inputs: Vec<String> = (0..108)
            .map(|i| format!("chan{i:04}"))
            .chain(std::iter::once("chan0000".to_owned()))
            .collect();
        let source = stub.source();
        let out = source.resolve_logins(&inputs).await.unwrap();
        assert_eq!(out.len(), 109);
        assert_eq!(stub.request_count(), 2);
        for (i, (input, channel)) in out.iter().enumerate().take(108) {
            assert_eq!(input, &format!("chan{i:04}"));
            let channel = channel
                .as_ref()
                .unwrap_or_else(|| panic!("chan{i:04} resolves"));
            assert_eq!(channel.id, i.to_string());
            assert_eq!(channel.login_or_handle.as_deref(), Some(inputs[i].as_str()));
        }
        assert_eq!(out[108].1.as_ref().unwrap().id, "0");
        assert_eq!(out[107].1.as_ref().unwrap().id, "107");
    }

    #[tokio::test]
    async fn resolve_logins_invalid_inputs_make_no_request() {
        let stub = Stub::start().await;
        let inputs = vec!["ab".to_owned(), "@".to_owned(), "not a login".to_owned()];
        let source = stub.source();
        let out = source.resolve_logins(&inputs).await.unwrap();
        assert_eq!(out.len(), 3);
        assert!(out.iter().all(|(_, c)| c.is_none()));
        assert_eq!(stub.request_count(), 0);
    }

    #[tokio::test]
    async fn resolve_logins_unknown_login_is_none() {
        let stub = Stub::start().await;
        stub.push(
            200,
            &gql_body(vec![json!(null), user_body("known", "7", json!(null))]),
        );
        let source = stub.source();
        let inputs = vec!["nobody".to_owned(), "@Known".to_owned()];
        let out = source.resolve_logins(&inputs).await.unwrap();
        assert!(out[0].1.is_none());
        let known = out[1].1.as_ref().unwrap();
        assert_eq!(known.id, "7");
        assert_eq!(known.login_or_handle.as_deref(), Some("known"));
    }

    #[tokio::test]
    async fn resolve_logins_outage_propagates() {
        let stub = Stub::start().await;
        stub.push(429, "{}");
        let source = stub.source();
        let inputs = vec!["somechan".to_owned()];
        assert!(matches!(
            source.resolve_logins(&inputs).await,
            Err(SourceError::Throttled)
        ));
    }

    #[tokio::test]
    #[ignore = "requires network access to Twitch"]
    async fn net_twitch_resolves_and_reports_live() {
        let source = TwitchSource::web();
        let channel = source
            .resolve_channel("twitch")
            .await
            .expect("resolves the twitch account");
        assert_eq!(channel.id, "12826");
        let statuses = source
            .live_status(std::slice::from_ref(&channel))
            .await
            .expect("live status for one channel");
        assert_eq!(statuses.len(), 1);
    }

    fn playback_user(stream: serde_json::Value) -> serde_json::Value {
        json!({
            "id": "12826",
            "login": "coolchan",
            "displayName": "CoolChan",
            "stream": stream,
        })
    }

    fn playback_token() -> serde_json::Value {
        json!({
            "value": "{\"token\":\"deadbeef\",\"expires\":\"2026-11-21T10:00:00Z\"}",
            "signature": "abc123def456",
        })
    }

    fn playback_body(user: serde_json::Value, token: Option<serde_json::Value>) -> String {
        json!({
            "data": { "streamPlaybackAccessToken": token, "user": user },
            "errors": [],
        })
        .to_string()
    }

    fn live_stream_with_game() -> serde_json::Value {
        json!({
            "id": "43000000001",
            "title": "Long run",
            "viewersCount": 4242,
            "createdAt": "2026-11-20T06:38:51Z",
            "type": "live",
            "game": { "displayName": "Just Chatting" },
        })
    }

    const USHER_MASTER: &str = "#EXTM3U\n\
        #EXT-X-INDEPENDENT-SEGMENTS\n\
        #EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"audio_0\",NAME=\"audio\",DEFAULT=YES,URI=\"https://usher.example/api/channel/hls/coolchan.m3u8?sig=1&token=t&quality=audio_only\"\n\
        #EXT-X-STREAM-INF:BANDWIDTH=5505600,AVERAGE-BANDWIDTH=5124300,RESOLUTION=1280x720,FRAME-RATE=60.000,CODECS=\"avc1.640020,mp4a.40.2\",AUDIO=\"audio_0\"\n\
        https://usher.example/api/channel/hls/coolchan.m3u8?sig=1&token=t&quality=720p60\n\
        #EXT-X-STREAM-INF:BANDWIDTH=405600,AVERAGE-BANDWIDTH=405600,RESOLUTION=0x0,CODECS=\"mp4a.40.2\",AUDIO=\"audio_0\"\n\
        https://usher.example/api/channel/hls/coolchan.m3u8?sig=1&token=t&quality=audio_only\n";

    #[tokio::test]
    async fn playback_live_returns_master_and_variants() {
        let stub = Stub::start().await;
        stub.push(
            200,
            &playback_body(
                playback_user(live_stream_with_game()),
                Some(playback_token()),
            ),
        );
        stub.push_ct(200, USHER_MASTER, "application/vnd.apple.mpegurl");
        let playback = stub
            .playback_source()
            .playback("coolchan")
            .await
            .expect("live playback");
        assert_eq!(playback.channel_id, "12826");
        assert_eq!(playback.login, "coolchan");
        assert_eq!(playback.channel_name.as_deref(), Some("CoolChan"));
        assert_eq!(playback.title.as_deref(), Some("Long run"));
        assert_eq!(playback.game.as_deref(), Some("Just Chatting"));
        assert_eq!(playback.viewers, Some(4242));
        assert!(playback.started_ms.unwrap_or(0) > 0, "started parsed");
        assert!(playback.master_url.contains("coolchan.m3u8"), "master url");
        assert!(playback.master_url.contains("sig=abc123def456"), "sig sent");
        assert!(playback.master_url.contains("token=%7B"), "token encoded");
        assert!(
            playback.master_url.contains("allow_source=true"),
            "params sent"
        );
        assert!(
            playback.master_url.contains("supported_codecs=avc1"),
            "codecs sent"
        );
        assert_eq!(playback.variants.len(), 2, "both STREAM-INF variants");
        let video = &playback.variants[0];
        assert_eq!(video.label, "720p60");
        assert_eq!((video.width, video.height), (1280, 720));
        assert_eq!(video.bandwidth, 5505600);
        assert!((video.frame_rate - 60.0).abs() < f64::EPSILON, "frame rate");
        assert!(!video.audio_only, "the video variant carries video");
        let audio = &playback.variants[1];
        assert_eq!(audio.label, "audio_only");
        assert!(audio.audio_only, "the 0x0 variant is audio-only");
        assert_eq!(stub.request_count(), 2, "one token plus one master");
    }

    #[tokio::test]
    async fn playback_offline_channel_is_unavailable() {
        let stub = Stub::start().await;
        stub.push(
            200,
            &playback_body(playback_user(serde_json::Value::Null), None),
        );
        let error = stub
            .playback_source()
            .playback("coolchan")
            .await
            .expect_err("offline");
        assert!(
            matches!(&error, SourceError::Unavailable { reason }
                if reason == "channel is offline"),
            "{error:?}"
        );
        assert_eq!(stub.request_count(), 1, "no playlist fetch for offline");
    }

    #[tokio::test]
    async fn playback_unknown_channel_is_not_found() {
        let stub = Stub::start().await;
        stub.push(200, &playback_body(serde_json::Value::Null, None));
        assert!(matches!(
            stub.playback_source().playback("nopechan").await,
            Err(SourceError::NotFound)
        ));
    }

    #[tokio::test]
    async fn playback_live_without_token_is_unavailable() {
        let stub = Stub::start().await;
        stub.push(
            200,
            &playback_body(playback_user(live_stream_with_game()), None),
        );
        assert!(matches!(
            stub.playback_source().playback("coolchan").await,
            Err(SourceError::Unavailable { .. })
        ));
    }

    #[tokio::test]
    async fn playback_rerun_counts_as_offline() {
        let stub = Stub::start().await;
        let rerun = json!({
            "id": "43000000002", "title": "R", "viewersCount": 3,
            "createdAt": "2026-11-20T06:00:00Z", "type": "rerun",
        });
        stub.push(
            200,
            &playback_body(playback_user(rerun), Some(playback_token())),
        );
        assert!(matches!(
            stub.playback_source().playback("coolchan").await,
            Err(SourceError::Unavailable { .. })
        ));
    }

    #[tokio::test]
    async fn fetch_manifest_rejects_non_playlists() {
        let stub = Stub::start().await;
        stub.push_ct(200, "{}", "application/json");
        let url = format!("http://{}/api/channel/hls/x.m3u8", stub.addr);
        assert!(matches!(
            stub.source().fetch_manifest(&url).await,
            Err(SourceError::Other(_))
        ));
    }

    #[test]
    fn parse_master_resolves_relative_and_labels() {
        let master = "#EXTM3U\n\
            #EXT-X-STREAM-INF:BANDWIDTH=800000,RESOLUTION=640x360,CODECS=\"avc1.4d001f,mp4a.40.2\"\n\
            low.m3u8?sig=7\n\
            #EXT-X-STREAM-INF:BANDWIDTH=120000,CODECS=\"mp4a.40.2\"\n\
            /audio/index.m3u8\n\
            #EXT-X-ENDLIST\n";
        let variants = parse_master(master, "https://usher.example/api/channel/hls/c.m3u8");
        assert_eq!(variants.len(), 2, "both variants parse");
        assert_eq!(variants[0].label, "v1", "no quality param falls back");
        assert_eq!(
            variants[0].url, "https://usher.example/api/channel/hls/low.m3u8?sig=7",
            "a bare name resolves like any relative URL, against the master's directory"
        );
        assert!(
            (variants[0].frame_rate - 0.0).abs() < f64::EPSILON,
            "no fps"
        );
        assert_eq!(variants[1].label, "audio", "audio-only fallback");
        assert!(variants[1].audio_only, "no RESOLUTION is audio-only");
        assert_eq!(variants[1].url, "https://usher.example/audio/index.m3u8");
    }

    #[test]
    fn master_variant_survives_quoted_commas() {
        let variant =
            master_variant("BANDWIDTH=6000,CODECS=\"avc1.640032,mp4a.40.2\",RESOLUTION=1920x1080");
        assert_eq!(variant.bandwidth, 6000);
        assert_eq!((variant.width, variant.height), (1920, 1080));
        assert!(!variant.audio_only, "a real resolution is video");
    }
}
