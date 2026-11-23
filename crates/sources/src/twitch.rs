//! Twitch source backed by the public web GraphQL API (see
//! [`twitch::gql`]).
//!
//! `resolve_channel` and the batched `live_status` work against the
//! unauthenticated GQL endpoint (the same public web Client-ID every
//! browser sends); `channel_items` and `playback` are not implemented yet.

use std::future::Future;

use url::Url;

use model::source::{ChannelRef, Item, LiveStatus, Playback, Service};

use crate::error::SourceError;
use crate::source::Source;
use crate::twitch::gql::GqlUser;
use crate::twitch::gql::{BATCH_SIZE, GqlRequest, GqlResponse, USERS_QUERY, WEB_CLIENT_ID};

mod gql;

/// A `Source` for Twitch, talking to the public web GQL endpoint.
pub struct TwitchSource {
    http: reqwest::Client,
    base_url: Url,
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
    pub fn new(http: reqwest::Client, base_url: Url) -> Self {
        Self { http, base_url }
    }

    /// Sends one GQL `users` request and maps the transport errors onto
    /// [`SourceError`] (429 -> [`SourceError::Throttled`], 5xx and timeouts
    /// -> [`SourceError::Other`]).
    async fn users(&self, logins: &[&str]) -> Result<Vec<Option<GqlUser>>, SourceError> {
        let body = GqlRequest {
            operation_name: "Users",
            variables: serde_json::json!({ "logins": logins }),
            query: USERS_QUERY,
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
        Ok(parsed.data.and_then(|d| d.users).unwrap_or_default())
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
    struct Stub {
        addr: SocketAddr,
        requests: Arc<AtomicUsize>,
        canned: Arc<Mutex<VecDeque<(u16, String)>>>,
    }

    impl Stub {
        async fn start() -> Self {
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

        fn push(&self, status: u16, body: &str) {
            self.canned
                .lock()
                .unwrap()
                .push_back((status, body.to_owned()));
        }

        fn url(&self) -> Url {
            Url::parse(&format!("http://{}/gql", self.addr)).unwrap()
        }

        fn request_count(&self) -> usize {
            self.requests.load(Ordering::SeqCst)
        }

        fn source(&self) -> TwitchSource {
            TwitchSource::new(reqwest::Client::new(), self.url())
        }
    }

    async fn serve_loop(
        listener: tokio::net::TcpListener,
        requests: Arc<AtomicUsize>,
        canned: Arc<Mutex<VecDeque<(u16, String)>>>,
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
        canned: &Mutex<VecDeque<(u16, String)>>,
    ) -> std::io::Result<()> {
        use tokio::io::AsyncWriteExt;
        let mut socket = socket;
        requests.fetch_add(1, Ordering::SeqCst);
        drain_request(&mut socket).await?;
        let (status, body) = canned
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or((500, json!({ "errors": [] }).to_string()));
        let reason = match status {
            200 => "OK",
            429 => "Too Many Requests",
            _ => "Internal Server Error",
        };
        let response = format!(
            "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\n\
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
    #[ignore]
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
}
