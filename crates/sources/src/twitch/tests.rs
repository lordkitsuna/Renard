use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::json;

use super::*;
use crate::twitch::usher::master_variant;

/// A minimal local GQL stub: replies with canned responses in order and
/// counts the requests it received.
pub(super) struct Stub {
    addr: SocketAddr,
    requests: Arc<AtomicUsize>,
    canned: Arc<Mutex<VecDeque<(u16, String, String)>>>,
    heads: Arc<Mutex<Vec<String>>>,
}

impl Stub {
    pub(super) async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let requests = Arc::new(AtomicUsize::new(0));
        let canned = Arc::new(Mutex::new(VecDeque::new()));
        let heads = Arc::new(Mutex::new(Vec::new()));
        tokio::spawn(serve_loop(
            listener,
            Arc::clone(&requests),
            Arc::clone(&canned),
            Arc::clone(&heads),
        ));
        Self {
            addr,
            requests,
            canned,
            heads,
        }
    }

    /// The request heads received so far (request line and headers).
    pub(super) fn heads(&self) -> Vec<String> {
        self.heads.lock().unwrap().clone()
    }

    pub(super) fn push(&self, status: u16, body: &str) {
        self.push_ct(status, body, "application/json");
    }

    pub(super) fn push_ct(&self, status: u16, body: &str, content_type: &str) {
        self.canned
            .lock()
            .unwrap()
            .push_back((status, body.to_owned(), content_type.to_owned()));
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
    heads: Arc<Mutex<Vec<String>>>,
) {
    loop {
        let Ok((socket, _)) = listener.accept().await else {
            return;
        };
        let requests = Arc::clone(&requests);
        let canned = Arc::clone(&canned);
        let heads = Arc::clone(&heads);
        tokio::spawn(async move {
            let _ = serve_one(socket, &requests, &canned, &heads).await;
        });
    }
}

async fn serve_one(
    socket: tokio::net::TcpStream,
    requests: &AtomicUsize,
    canned: &Mutex<VecDeque<(u16, String, String)>>,
    heads: &Mutex<Vec<String>>,
) -> std::io::Result<()> {
    use tokio::io::AsyncWriteExt;
    let mut socket = socket;
    requests.fetch_add(1, Ordering::SeqCst);
    let head = drain_request(&mut socket).await?;
    heads.lock().unwrap().push(head);
    let (status, body, content_type) = canned.lock().unwrap().pop_front().unwrap_or((
        500,
        json!({ "errors": [] }).to_string(),
        "application/json".to_owned(),
    ));
    let reason = match status {
        200 => "OK",
        401 => "Unauthorized",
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

/// Reads one HTTP request (head plus the Content-Length body) so the
/// client's request is fully consumed; returns the head.
async fn drain_request(socket: &mut tokio::net::TcpStream) -> std::io::Result<String> {
    use tokio::io::AsyncReadExt;
    let mut buf: Vec<u8> = Vec::new();
    let mut tmp = [0u8; 4096];
    loop {
        if let Some(head_end) = head_end(&buf) {
            let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
            if buf.len() >= head_end + content_length(&head) {
                return Ok(head);
            }
        } else if buf.len() > 100_000 {
            return Ok(String::from_utf8_lossy(&buf).into_owned());
        }
        let n = socket.read(&mut tmp).await?;
        if n == 0 {
            return Ok(String::from_utf8_lossy(&buf).into_owned());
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
async fn playback_rejects_a_login_that_is_not_plain_without_a_request() {
    let stub = Stub::start().await;
    for bad in ["//evil.example/x", "../vod/1", "chan?x=1", "Chan", ""] {
        assert!(
            matches!(
                stub.playback_source().playback(bad).await,
                Err(SourceError::NotFound)
            ),
            "{bad:?} must be refused"
        );
    }
    assert_eq!(
        stub.request_count(),
        0,
        "nothing is fetched for a bad login"
    );
}

#[tokio::test]
async fn playback_ignores_a_hostile_login_in_the_answer() {
    let stub = Stub::start().await;
    let mut user = playback_user(live_stream_with_game());
    user["login"] = json!("//evil.example/steal");
    stub.push(200, &playback_body(user, Some(playback_token())));
    stub.push_ct(200, USHER_MASTER, "application/vnd.apple.mpegurl");
    let playback = stub
        .playback_source()
        .playback("coolchan")
        .await
        .expect("live playback");
    let master = Url::parse(&playback.master_url).expect("the master url parses");
    assert_eq!(
        master.host_str(),
        Some("127.0.0.1"),
        "the token stays on the usher host: {master}"
    );
    assert!(
        master.path().ends_with("/coolchan.m3u8"),
        "the requested login names the playlist: {master}"
    );
    assert_eq!(playback.login, "coolchan", "the hostile login is dropped");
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
    let url = format!("http://{}/api/channel/hls/x.m3u8", stub.addr);
    for (body, content_type) in [
        ("{}", "application/json"),
        ("<html>", "text/html"),
        ("\u{1}bytes", "binary/octet-stream"),
    ] {
        stub.push_ct(200, body, content_type);
        assert!(
            matches!(
                stub.source().fetch_manifest(&url).await,
                Err(SourceError::Other(_))
            ),
            "{content_type}"
        );
    }
}

#[tokio::test]
async fn fetch_manifest_takes_playlists_labelled_as_bytes() {
    let stub = Stub::start().await;
    let playlist = "#EXTM3U\n#EXTINF:10,\n0.ts\n";
    stub.push_ct(200, playlist, "binary/octet-stream");
    let url = format!("http://{}/v/index-dvr.m3u8", stub.addr);
    let fetched = stub.source().fetch_manifest(&url).await;
    assert_eq!(fetched.expect("a playlist"), playlist);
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

#[tokio::test]
async fn playback_as_sends_the_session_and_anonymous_does_not() {
    let stub = Stub::start().await;
    stub.push(
        200,
        &playback_body(
            playback_user(live_stream_with_game()),
            Some(playback_token()),
        ),
    );
    stub.push_ct(200, USHER_MASTER, "application/vnd.apple.mpegurl");
    stub.playback_source()
        .playback_as("coolchan", Some("faketoken123"))
        .await
        .expect("live playback");
    let heads = stub.heads();
    assert!(
        heads[0]
            .to_ascii_lowercase()
            .contains("authorization: oauth faketoken123"),
        "the token request carries the session"
    );
    assert!(
        !heads[1].to_ascii_lowercase().contains("authorization"),
        "the usher fetch carries no session"
    );

    let anonymous = Stub::start().await;
    anonymous.push(
        200,
        &playback_body(
            playback_user(live_stream_with_game()),
            Some(playback_token()),
        ),
    );
    anonymous.push_ct(200, USHER_MASTER, "application/vnd.apple.mpegurl");
    anonymous
        .playback_source()
        .playback("coolchan")
        .await
        .expect("live playback");
    assert!(
        !anonymous.heads()[0]
            .to_ascii_lowercase()
            .contains("authorization")
    );
}

#[tokio::test]
async fn a_refused_session_is_reported_as_such() {
    let stub = Stub::start().await;
    stub.push(401, r#"{"error":"Unauthorized","status":401}"#);
    let error = stub
        .playback_source()
        .playback_as("coolchan", Some("expiredtoken"))
        .await
        .expect_err("refused");
    assert!(
        matches!(&error, SourceError::Unavailable { reason } if reason == SESSION_REJECTED),
        "{error:?}"
    );
}

#[tokio::test]
async fn session_login_reads_the_account_or_none() {
    let stub = Stub::start().await;
    stub.push(200, r#"{"data":{"currentUser":{"login":"viewer_one"}}}"#);
    stub.push(200, r#"{"data":{"currentUser":null}}"#);
    stub.push(401, r#"{"error":"Unauthorized"}"#);
    stub.push(429, "{}");
    let source = stub.source();
    assert_eq!(
        source.session_login("good").await.expect("ok"),
        Some("viewer_one".to_owned())
    );
    assert_eq!(source.session_login("anonymous").await.expect("ok"), None);
    assert_eq!(source.session_login("bad").await.expect("ok"), None);
    assert!(matches!(
        source.session_login("busy").await,
        Err(SourceError::Throttled)
    ));
    assert!(
        stub.heads()[0]
            .to_ascii_lowercase()
            .contains("authorization: oauth good"),
        "the check sends the token"
    );
}

/// lib-4: the live poll answer also carries the channel's display name,
/// avatar and the stream's game; offline answers keep name and avatar.
#[tokio::test]
async fn live_status_carries_display_data() {
    let stub = Stub::start().await;
    stub.push(
        200,
        &gql_body(vec![
            json!({
                "id": "10", "login": "livech", "displayName": "Live Channel",
                "profileImageURL": "https://static-cdn.jtvnw.net/a.png",
                "stream": {"id": "1", "title": "T", "viewersCount": 3,
                           "createdAt": "2026-11-20T06:38:51Z", "type": "live",
                           "game": {"displayName": "Chess"}}
            }),
            json!({
                "id": "11", "login": "offch", "displayName": "",
                "profileImageURL": "https://static-cdn.jtvnw.net/b.png", "stream": null
            }),
        ]),
    );
    let source = stub.source();
    let statuses = source
        .live_status(&[ref_ch("10", "livech"), ref_ch("11", "offch")])
        .await
        .unwrap();
    assert_eq!(statuses[0].name.as_deref(), Some("Live Channel"));
    assert_eq!(
        statuses[0].avatar_url.as_deref(),
        Some("https://static-cdn.jtvnw.net/a.png")
    );
    assert_eq!(statuses[0].game.as_deref(), Some("Chess"));
    assert!(!statuses[1].live);
    assert_eq!(statuses[1].name, None, "an empty name is missing");
    assert_eq!(
        statuses[1].avatar_url.as_deref(),
        Some("https://static-cdn.jtvnw.net/b.png")
    );
    assert_eq!(statuses[1].game, None);
}

/// lib-5: a live stream's archive VOD id is reported; non-numeric ids and
/// non-live streams are not.
#[tokio::test]
async fn live_status_reports_the_archive_vod() {
    let stub = Stub::start().await;
    stub.push(
        200,
        &gql_body(vec![
            json!({"id": "10", "login": "a", "stream": {"id": "1", "title": "T",
                   "createdAt": "2026-11-20T06:38:51Z", "type": "live",
                   "archiveVideo": {"id": "2955846074"}}}),
            json!({"id": "11", "login": "b", "stream": {"id": "2", "title": "T",
                   "createdAt": "2026-11-20T06:38:51Z", "type": "live",
                   "archiveVideo": {"id": "not-a-number"}}}),
            json!({"id": "12", "login": "c", "stream": {"id": "3", "title": "T",
                   "createdAt": "2026-11-20T06:38:51Z", "type": "rerun",
                   "archiveVideo": {"id": "123"}}}),
        ]),
    );
    let source = stub.source();
    let statuses = source
        .live_status(&[ref_ch("10", "a"), ref_ch("11", "b"), ref_ch("12", "c")])
        .await
        .unwrap();
    assert_eq!(statuses[0].vod_id.as_deref(), Some("2955846074"));
    assert_eq!(statuses[1].vod_id, None);
    assert_eq!(statuses[2].vod_id, None, "a rerun is not live");
}
