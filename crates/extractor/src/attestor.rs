//! The visitor attestor (web-2): makes YouTube trust the visitor data the
//! web-client player requests use.
//!
//! YouTube refuses web-client SABR streams (protection status 2, then 3
//! after about a minute) unless the visitor data was attested: the web
//! player runs BotGuard on a challenge from the watch page, bound to the
//! playback, and posts the answer to `/api/stats/atr`. BotGuard detects
//! non-browser runtimes (rustypipe-botguard's jsdom), so a real Chromium
//! does it here: it opens one watch page, waits for that report and for
//! its own playback to be trusted, and hands over the page's
//! `VISITOR_DATA`. Measured 2026-12-21/22: the trust lasts more than 16
//! and less than 41 minutes, hence a refresh every 15 minutes and no use
//! after 25. A headful Chromium on its own Xvfb display was trusted in
//! every run (3 of 3, about 8 s each); headless Chromium mostly was not
//! (about 1 in 3 anonymous, 0 of 6 signed in), so Xvfb is the setup to
//! use and headless only the fallback.
//!
//! The browser is driven over the DevTools protocol (a websocket on a
//! random local port) with a throwaway profile that is deleted after each
//! run. Nothing here logs the visitor data.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::TcpStream;
use tokio::process::{Child, Command};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

/// The watch page the attestor opens (Big Buck Bunny: stable, and long
/// enough that the page keeps asking for media, so YouTube's trusted or
/// refused answer always arrives; a 19-second video was buffered whole in
/// the first request and the run timed out, seen 2026-12-22). The trust
/// it earns covers every video.
pub const ATTEST_VIDEO_ID: &str = "aqz-KE-bpKQ";

/// How often a new visitor is attested.
pub const REFRESH_INTERVAL: Duration = Duration::from_secs(15 * 60);

/// The wait before another try after a failed run.
pub const RETRY_INTERVAL: Duration = Duration::from_secs(5 * 60);

/// The wait after YouTube showed its bot check: more page loads from
/// this address only prolong the block.
pub const BLOCKED_INTERVAL: Duration = Duration::from_secs(60 * 60);

/// The wait after `failures` failed refreshes in a row: [`RETRY_INTERVAL`]
/// doubled for each one after the first (5, 10, 20, 40 minutes), at most
/// [`BLOCKED_INTERVAL`]. On a bad hour the old fixed 5 minutes loaded a
/// watch page about 10 times an hour from one address, which may itself
/// keep it untrusted.
#[must_use]
pub fn retry_wait(failures: u32) -> Duration {
    let doublings = failures.saturating_sub(1).min(8);
    RETRY_INTERVAL
        .saturating_mul(1u32 << doublings)
        .min(BLOCKED_INTERVAL)
}

/// An attested visitor is not used after this age (trust was gone at 41
/// minutes in the measurements; a missed refresh must not hand out a
/// visitor that is already refused).
pub const MAX_AGE: Duration = Duration::from_secs(25 * 60);

/// How long Chromium gets to exit on its own after `Browser.close`.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(5);

/// One run, from start to visitor data, at most this long.
const RUN_TIMEOUT: Duration = Duration::from_secs(90);

/// Why an attestation run failed.
#[derive(Debug, thiserror::Error)]
pub enum AttestError {
    /// The configured Chromium binary could not be started.
    #[error("chromium could not be started: {0}")]
    Spawn(#[source] std::io::Error),
    /// The configured Xvfb binary could not be started.
    #[error("Xvfb could not be started: {0}")]
    Xvfb(#[source] std::io::Error),
    /// Xvfb started but never reported its display number.
    #[error("Xvfb did not report a display")]
    NoDisplay,
    /// Chromium exited or never printed its DevTools endpoint.
    #[error("chromium did not report a DevTools endpoint")]
    NoDevtools,
    /// The DevTools connection or a command failed.
    #[error("DevTools: {0}")]
    Devtools(String),
    /// The page answered but holds no visitor data.
    #[error("the page has no visitor data")]
    NoVisitorData,
    /// The page's own playback was refused (protection status 3): YouTube
    /// did not trust this run's visitor.
    #[error("YouTube did not trust the attested visitor")]
    Untrusted,
    /// The watch page did not play (`playabilityStatus` was not OK, e.g.
    /// "Sign in to confirm you're not a bot"): this address is blocked
    /// for now.
    #[error("YouTube shows its bot check to this address ({0})")]
    Blocked(String),
    /// The run took longer than 90 seconds (the page never reported).
    #[error("attestation timed out")]
    Timeout,
}

/// Chromium runs per attestation: headless runs are not all trusted
/// (measured: about one in three), so a refused run is retried once at
/// once. Kept small: many watch-page loads in a row from one address
/// earned it YouTube's bot check (measured 2026-12-21).
pub const ATTEMPTS: u32 = 2;

/// The attestor: the current attested visitor data and the background
/// refresh. Cheap to clone (shared state).
#[derive(Clone)]
pub struct Attestor {
    inner: Arc<Inner>,
}

struct Inner {
    chromium: PathBuf,
    xvfb: Option<PathBuf>,
    work_dir: PathBuf,
    current: Mutex<Option<(String, Instant)>>,
    runs: AtomicU64,
    /// Set when the extractor met YouTube's bot check: no runs before.
    paused_until: Mutex<Option<Instant>>,
}

impl Attestor {
    /// An attestor using the `chromium` binary, headful on a display of
    /// its own when `xvfb` names an Xvfb binary, headless otherwise.
    /// Throwaway profiles live in `work_dir` (created on demand, each
    /// removed after its run).
    #[must_use]
    pub fn new(chromium: PathBuf, xvfb: Option<PathBuf>, work_dir: PathBuf) -> Self {
        Self {
            inner: Arc::new(Inner {
                chromium,
                xvfb,
                work_dir,
                current: Mutex::new(None),
                runs: AtomicU64::new(0),
                paused_until: Mutex::new(None),
            }),
        }
    }

    /// The attested visitor data, while younger than [`MAX_AGE`].
    #[must_use]
    pub fn visitor_data(&self) -> Option<String> {
        let current = self.inner.current.lock().ok()?;
        current
            .as_ref()
            .filter(|(_, at)| at.elapsed() < MAX_AGE)
            .map(|(visitor_data, _)| visitor_data.clone())
    }

    /// Pauses the refresh for [`BLOCKED_INTERVAL`]: the extractor's own
    /// requests met YouTube's bot check, so this address is flagged and
    /// more watch-page loads would only prolong it. True when this call
    /// started a pause (false while one is already running).
    pub fn note_bot_check(&self) -> bool {
        let Ok(mut paused) = self.inner.paused_until.lock() else {
            return false;
        };
        let now = Instant::now();
        if paused.is_some_and(|until| until > now) {
            return false;
        }
        *paused = Some(now + BLOCKED_INTERVAL);
        true
    }

    /// Whether a bot-check pause is running: this address is flagged.
    pub fn paused(&self) -> bool {
        self.paused_for().is_some()
    }

    /// How long the refresh must still wait after a bot check, if at all.
    fn paused_for(&self) -> Option<Duration> {
        let paused = self.inner.paused_until.lock().ok()?;
        paused
            .and_then(|until| until.checked_duration_since(Instant::now()))
            .filter(|wait| !wait.is_zero())
    }

    /// Runs Chromium once and, on success, makes its visitor data current.
    ///
    /// # Errors
    ///
    /// [`AttestError`] when Chromium cannot start, the page never reports
    /// its attestation within 90 seconds, or no visitor data is found.
    pub async fn attest(&self) -> Result<(), AttestError> {
        let mut last = AttestError::Timeout;
        for _ in 0..ATTEMPTS {
            let run = self.inner.runs.fetch_add(1, Ordering::Relaxed);
            match run_once(&self.inner, run).await {
                Ok(visitor_data) => {
                    if let Ok(mut current) = self.inner.current.lock() {
                        *current = Some((visitor_data, Instant::now()));
                    }
                    return Ok(());
                }
                // Chromium itself is missing or broken, or the address is
                // blocked: another run now cannot help.
                Err(
                    error @ (AttestError::Spawn(_)
                    | AttestError::Xvfb(_)
                    | AttestError::NoDisplay
                    | AttestError::Blocked(_)),
                ) => {
                    return Err(error);
                }
                Err(error) => last = error,
            }
        }
        Err(last)
    }

    /// Attests now and then every [`REFRESH_INTERVAL`] (after failures:
    /// [`retry_wait`], growing with each one in a row; after a bot check:
    /// [`BLOCKED_INTERVAL`]), for as long as the runtime lives, and holds
    /// off while [`Attestor::note_bot_check`] paused it. `report` sees
    /// every result (the server logs them; this crate has no logger).
    pub fn spawn_refresh<F>(&self, report: F)
    where
        F: Fn(&Result<(), AttestError>) + Send + 'static,
    {
        let attestor = self.clone();
        tokio::spawn(async move {
            // Profiles left by a crashed or killed earlier server.
            let _ = tokio::fs::remove_dir_all(&attestor.inner.work_dir).await;
            let mut failures = 0u32;
            loop {
                if let Some(wait) = attestor.paused_for() {
                    tokio::time::sleep(wait).await;
                    continue;
                }
                let result = attestor.attest().await;
                let wait = match &result {
                    Ok(()) => {
                        failures = 0;
                        REFRESH_INTERVAL
                    }
                    Err(AttestError::Blocked(_)) => BLOCKED_INTERVAL,
                    Err(_) => {
                        failures = failures.saturating_add(1);
                        retry_wait(failures)
                    }
                };
                report(&result);
                tokio::time::sleep(wait).await;
            }
        });
    }
}

/// One run in its own profile directory, removed afterwards whatever
/// happened (Chromium and Xvfb are killed when dropped).
async fn run_once(inner: &Inner, run: u64) -> Result<String, AttestError> {
    let profile = inner
        .work_dir
        .join(format!("profile-{}-{run}", std::process::id()));
    let drive = drive(&inner.chromium, inner.xvfb.as_deref(), &profile);
    let result = tokio::time::timeout(RUN_TIMEOUT, drive)
        .await
        .unwrap_or(Err(AttestError::Timeout));
    // Best effort: Chromium's helper processes may still hold the profile
    // for a moment after the browser exited; a leftover only costs disk
    // space, the next run uses a new name and startup clears the folder.
    if tokio::fs::remove_dir_all(&profile).await.is_err() {
        tokio::time::sleep(Duration::from_millis(500)).await;
        let _ = tokio::fs::remove_dir_all(&profile).await;
    }
    result
}

/// Starts Xvfb (when configured), the display's number from
/// `-displayfd`; the server is killed when the child is dropped.
async fn start_xvfb(xvfb: &Path) -> Result<(Child, String), AttestError> {
    let mut child = Command::new(xvfb)
        .args([
            "-displayfd",
            "1",
            "-screen",
            "0",
            "1920x1080x24",
            "-nolisten",
            "tcp",
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(AttestError::Xvfb)?;
    let stdout = child.stdout.take().ok_or(AttestError::NoDisplay)?;
    let mut line = String::new();
    BufReader::new(stdout)
        .read_line(&mut line)
        .await
        .map_err(|_| AttestError::NoDisplay)?;
    let display = display_name(&line).ok_or(AttestError::NoDisplay)?;
    Ok((child, display))
}

/// The X display (":99") for the number Xvfb wrote with `-displayfd`.
#[must_use]
pub fn display_name(displayfd_line: &str) -> Option<String> {
    let number = displayfd_line.trim();
    (!number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())).then(|| format!(":{number}"))
}

/// Starts Chromium (on its own Xvfb display, or headless), opens the
/// watch page, waits for its `/api/stats/atr` report and reads the page's
/// visitor data.
async fn drive(
    chromium: &Path,
    xvfb: Option<&Path>,
    profile: &Path,
) -> Result<String, AttestError> {
    let mut browser = Browser::launch(chromium, xvfb, profile, &[]).await?;
    let visitor_data = browser.cdp.attest_page().await;
    browser.close().await;
    visitor_data
}

/// One running Chromium (and its Xvfb display, when configured) driven
/// over DevTools: the attestor's throwaway browser and the session
/// keeper's long-lived one.
pub(crate) struct Browser {
    child: Child,
    display: Option<(Child, String)>,
    /// The DevTools connection to the browser target.
    pub(crate) cdp: Cdp,
}

impl Browser {
    /// Starts Chromium with `profile` as its user data directory (on its
    /// own Xvfb display, or headless) plus `extra` flags, and connects to
    /// its DevTools endpoint.
    pub(crate) async fn launch(
        chromium: &Path,
        xvfb: Option<&Path>,
        profile: &Path,
        extra: &[&str],
    ) -> Result<Self, AttestError> {
        let display = match xvfb {
            Some(xvfb) => Some(start_xvfb(xvfb).await?),
            None => None,
        };
        // The profile holds Chromium's `DevToolsActivePort` file and its
        // crash dumps (which may hold a session's cookies): only the
        // service user may read it.
        create_private_dir(profile)
            .await
            .map_err(AttestError::Spawn)?;
        let mut command = Command::new(chromium);
        match &display {
            Some((_, name)) => {
                command
                    .env("DISPLAY", name)
                    .env_remove("WAYLAND_DISPLAY")
                    .arg("--ozone-platform=x11");
            }
            None => {
                command.arg("--headless");
            }
        }
        let mut child = command
            .args([
                "--remote-debugging-port=0",
                "--remote-debugging-address=127.0.0.1",
                "--no-first-run",
                "--no-default-browser-check",
                "--mute-audio",
                "--autoplay-policy=no-user-gesture-required",
                // Without this, Chromium under DevTools control sets
                // navigator.webdriver, and YouTube does not trust the visitor.
                "--disable-blink-features=AutomationControlled",
                "--window-size=1366,900",
                "--lang=en-US",
            ])
            .args(extra)
            .arg(format!("--user-data-dir={}", profile.display()))
            // Everything Chromium writes (crash reports, caches) goes into the
            // profile, never the service user's home (systemd's
            // ProtectHome=true makes that unwritable and Chromium fail).
            .env("HOME", profile)
            .env("XDG_CONFIG_HOME", profile.join(".config"))
            .env("XDG_CACHE_HOME", profile.join(".cache"))
            .arg("about:blank")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(AttestError::Spawn)?;
        let stderr = child.stderr.take().ok_or(AttestError::NoDevtools)?;
        let mut lines = BufReader::new(stderr).lines();
        let endpoint = loop {
            match lines.next_line().await {
                Ok(Some(line)) => {
                    if let Some(endpoint) = devtools_endpoint(&line) {
                        break endpoint;
                    }
                }
                _ => return Err(AttestError::NoDevtools),
            }
        };
        // Keep draining stderr so Chromium never blocks on a full pipe.
        tokio::spawn(async move { while let Ok(Some(_)) = lines.next_line().await {} });
        let (socket, _) = tokio_tungstenite::connect_async(endpoint.as_str())
            .await
            .map_err(|error| AttestError::Devtools(error.to_string()))?;
        Ok(Self {
            child,
            display,
            cdp: Cdp::new(socket),
        })
    }

    /// Closes the browser and its display.
    pub(crate) async fn close(mut self) {
        let _ = self.cdp.call(None, "Browser.close", json!({})).await;
        // Let Chromium shut down its helper processes itself: killed at once,
        // they are orphaned to process 1 (measured: 6 per run, 4 after a
        // clean exit; the crash handler and zygote detach on purpose). When
        // process 1 is Renard itself it never reaps them: see the startup
        // warning in the server.
        if tokio::time::timeout(SHUTDOWN_GRACE, self.child.wait())
            .await
            .is_err()
        {
            let _ = self.child.kill().await;
        }
        if let Some((mut xvfb, _)) = self.display {
            let _ = xvfb.kill().await;
        }
    }
}

/// Creates `path` (and missing parents) readable by the service user
/// only (mode 0700); an existing directory is left as it is.
pub(crate) async fn create_private_dir(path: &Path) -> std::io::Result<()> {
    let mut builder = tokio::fs::DirBuilder::new();
    builder.recursive(true).mode(0o700);
    builder.create(path).await
}

/// Chromium's own user agent with the headless marker removed: YouTube
/// does not trust a "HeadlessChrome" visitor. It is applied through
/// DevTools (`Emulation.setUserAgentOverride`) together with matching
/// client hints, because the `--user-agent` flag leaves the `sec-ch-ua`
/// hints saying "HeadlessChrome".
#[must_use]
pub fn normal_user_agent(browser_user_agent: &str) -> String {
    browser_user_agent.replace("HeadlessChrome", "Chrome")
}

/// The major version in a user agent's "Chrome/159.0.0.0" token.
fn chrome_major(user_agent: &str) -> Option<&str> {
    let rest = &user_agent[user_agent.find("Chrome/")? + "Chrome/".len()..];
    let major = rest.split('.').next()?;
    (!major.is_empty() && major.bytes().all(|b| b.is_ascii_digit())).then_some(major)
}

/// `Emulation.setUserAgentOverride` parameters: the normal user agent and
/// client hints that name Chromium, not HeadlessChrome.
fn user_agent_override(browser_user_agent: &str) -> Value {
    let user_agent = normal_user_agent(browser_user_agent);
    let major = chrome_major(&user_agent).unwrap_or("0").to_owned();
    let brands = json!([
        { "brand": "Chromium", "version": major },
        { "brand": "Not_A Brand", "version": "24" },
    ]);
    json!({
        "userAgent": user_agent,
        "acceptLanguage": "en-US,en",
        "platform": "Linux x86_64",
        "userAgentMetadata": {
            "brands": brands,
            "platform": "Linux",
            "platformVersion": "",
            "architecture": "x86",
            "model": "",
            "mobile": false,
        },
    })
}

/// The browser DevTools websocket from Chromium's stderr line
/// "DevTools listening on ws://127.0.0.1:PORT/devtools/browser/ID"; only
/// a loopback endpoint is accepted.
#[must_use]
pub fn devtools_endpoint(line: &str) -> Option<String> {
    let start = line.find("ws://")?;
    let endpoint = line[start..].trim();
    endpoint
        .starts_with("ws://127.0.0.1:")
        .then(|| endpoint.to_owned())
}

/// Whether a DevTools event is the page's attestation report answer.
fn is_report_response(message: &Value) -> bool {
    message["method"] == "Network.responseReceived"
        && message["params"]["response"]["url"]
            .as_str()
            .is_some_and(|url| url.contains("/api/stats/atr"))
}

/// The watch page's playability status (`null` before the player loaded).
const PLAYABILITY_EXPRESSION: &str = "(window.ytInitialPlayerResponse && ytInitialPlayerResponse.playabilityStatus \
     && ytInitialPlayerResponse.playabilityStatus.status) || null";

/// The playability status when it says the page will not play ("OK" and
/// a missing status are not blocks).
fn blocked_status(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|status| *status != "OK")
        .map(str::to_owned)
}

/// Whether a response URL is one of the page's own SABR requests.
fn is_sabr_url(url: &str) -> bool {
    url.contains(".googlevideo.com/videoplayback") && url.contains("sabr=1")
}

/// The STREAM_PROTECTION_STATUS values (UMP part 58, protobuf field 1) in
/// a SABR response body. A small scanner of its own: the `sabr` crate
/// depends on this one.
#[must_use]
pub fn protection_statuses(body: &[u8]) -> Vec<i64> {
    let mut statuses = Vec::new();
    let mut pos = 0;
    while pos < body.len() {
        let Some((part_type, next)) = ump_varint(body, pos) else {
            break;
        };
        let Some((size, next)) = ump_varint(body, next) else {
            break;
        };
        let Some(end) = usize::try_from(size)
            .ok()
            .and_then(|size| next.checked_add(size))
        else {
            break;
        };
        let Some(payload) = body.get(next..end) else {
            break;
        };
        if part_type == 58
            && let Some(status) = first_varint_field(payload)
        {
            statuses.push(status);
        }
        pos = end;
    }
    statuses
}

/// A UMP variable-length integer at `pos` (the first byte's leading one
/// bits give the length) and the position after it.
fn ump_varint(buf: &[u8], pos: usize) -> Option<(u64, usize)> {
    let first = *buf.get(pos)?;
    let len = match first {
        0x00..=0x7f => 1,
        0x80..=0xbf => 2,
        0xc0..=0xdf => 3,
        0xe0..=0xef => 4,
        _ => 5,
    };
    let bytes = buf.get(pos..pos.checked_add(len)?)?;
    let value = match *bytes {
        [a] => u64::from(a),
        [a, b] => u64::from(a & 0x3f) + 64 * u64::from(b),
        [a, b, c] => u64::from(a & 0x1f) + 32 * (u64::from(b) + 256 * u64::from(c)),
        [a, b, c, d] => {
            u64::from(a & 0x0f) + 16 * (u64::from(b) + 256 * (u64::from(c) + 256 * u64::from(d)))
        }
        [_, b, c, d, e] => u64::from(u32::from_le_bytes([b, c, d, e])),
        _ => return None,
    };
    Some((value, pos + len))
}

/// A protobuf varint at `*pos`, advancing it.
fn proto_varint(buf: &[u8], pos: &mut usize) -> Option<u64> {
    let mut value = 0u64;
    let mut shift = 0u32;
    loop {
        let byte = *buf.get(*pos)?;
        *pos += 1;
        value |= u64::from(byte & 0x7f).checked_shl(shift)?;
        if byte < 0x80 {
            return Some(value);
        }
        shift += 7;
        if shift > 63 {
            return None;
        }
    }
}

/// Field 1 of a protobuf message, when it is a varint.
fn first_varint_field(message: &[u8]) -> Option<i64> {
    let mut pos = 0;
    while pos < message.len() {
        let key = proto_varint(message, &mut pos)?;
        match key & 7 {
            0 => {
                let value = proto_varint(message, &mut pos)?;
                if key >> 3 == 1 {
                    return i64::try_from(value).ok();
                }
            }
            1 => pos = pos.checked_add(8)?,
            2 => {
                let len = usize::try_from(proto_varint(message, &mut pos)?).ok()?;
                pos = pos.checked_add(len)?;
            }
            5 => pos = pos.checked_add(4)?,
            _ => return None,
        }
    }
    None
}

/// A minimal DevTools client: numbered commands, flattened sessions, and
/// a queue for the events that arrive while a command waits.
pub(crate) struct Cdp {
    socket: WebSocketStream<MaybeTlsStream<TcpStream>>,
    next_id: u64,
    events: std::collections::VecDeque<Value>,
    /// Set as soon as any read saw the report's response.
    reported: bool,
}

impl Cdp {
    fn new(socket: WebSocketStream<MaybeTlsStream<TcpStream>>) -> Self {
        Self {
            socket,
            next_id: 0,
            events: std::collections::VecDeque::new(),
            reported: false,
        }
    }

    /// Opens the watch page in a new tab and waits until the page sent its
    /// attestation report AND its own playback was accepted (protection
    /// status 1); then reads `ytcfg.get("VISITOR_DATA")`. A status 3 for
    /// the page's playback ends the run as [`AttestError::Untrusted`].
    async fn attest_page(&mut self) -> Result<String, AttestError> {
        let target = self
            .call(None, "Target.createTarget", json!({ "url": "about:blank" }))
            .await?;
        let target_id = target["targetId"]
            .as_str()
            .ok_or_else(|| AttestError::Devtools("no target id".to_owned()))?
            .to_owned();
        let attached = self
            .call(
                None,
                "Target.attachToTarget",
                json!({ "targetId": target_id, "flatten": true }),
            )
            .await?;
        let session = attached["sessionId"]
            .as_str()
            .ok_or_else(|| AttestError::Devtools("no session id".to_owned()))?
            .to_owned();
        let version = self.call(None, "Browser.getVersion", json!({})).await?;
        let browser_user_agent = version["userAgent"].as_str().unwrap_or_default().to_owned();
        self.call(
            Some(&session),
            "Emulation.setUserAgentOverride",
            user_agent_override(&browser_user_agent),
        )
        .await?;
        self.call(
            Some(&session),
            "Network.enable",
            json!({ "maxTotalBufferSize": 200_000_000, "maxResourceBufferSize": 50_000_000 }),
        )
        .await?;
        self.call(Some(&session), "Page.enable", json!({})).await?;
        let url = format!("https://www.youtube.com/watch?v={ATTEST_VIDEO_ID}");
        self.call(Some(&session), "Page.navigate", json!({ "url": url }))
            .await?;
        let mut sabr_requests = std::collections::HashSet::new();
        let mut trusted = false;
        while !(trusted && self.reported) {
            let event = self.next_event().await?;
            let params = &event["params"];
            match event["method"].as_str() {
                Some("Network.responseReceived")
                    if params["response"]["url"].as_str().is_some_and(is_sabr_url) =>
                {
                    if let Some(id) = params["requestId"].as_str() {
                        sabr_requests.insert(id.to_owned());
                    }
                }
                Some("Network.loadingFinished") => {
                    let Some(id) = params["requestId"].as_str() else {
                        continue;
                    };
                    if !sabr_requests.remove(id) {
                        continue;
                    }
                    let statuses = self.response_statuses(&session, id).await;
                    if statuses.contains(&3) {
                        return Err(AttestError::Untrusted);
                    }
                    trusted |= statuses.contains(&1);
                }
                Some("Page.loadEventFired") => {
                    let evaluated = self
                        .call(
                            Some(&session),
                            "Runtime.evaluate",
                            json!({
                                "expression": PLAYABILITY_EXPRESSION,
                                "returnByValue": true,
                            }),
                        )
                        .await?;
                    if let Some(status) = blocked_status(&evaluated["result"]["value"]) {
                        return Err(AttestError::Blocked(status));
                    }
                }
                _ => {}
            }
        }
        let evaluated = self
            .call(
                Some(&session),
                "Runtime.evaluate",
                json!({
                    "expression": "window.ytcfg && ytcfg.get('VISITOR_DATA')",
                    "returnByValue": true,
                }),
            )
            .await?;
        evaluated["result"]["value"]
            .as_str()
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .ok_or(AttestError::NoVisitorData)
    }

    /// The protection statuses in one finished SABR response (none when
    /// the body is gone from Chromium's buffer).
    async fn response_statuses(&mut self, session: &str, request_id: &str) -> Vec<i64> {
        use base64::Engine as _;
        let Ok(body) = self
            .call(
                Some(session),
                "Network.getResponseBody",
                json!({ "requestId": request_id }),
            )
            .await
        else {
            return Vec::new();
        };
        let text = body["body"].as_str().unwrap_or_default();
        let bytes = if body["base64Encoded"] == true {
            base64::engine::general_purpose::STANDARD
                .decode(text)
                .unwrap_or_default()
        } else {
            text.as_bytes().to_vec()
        };
        protection_statuses(&bytes)
    }

    /// Forgets the queued events (a caller that never reads them, like the
    /// session keeper, keeps the queue from growing).
    pub(crate) fn drop_events(&mut self) {
        self.events.clear();
    }

    /// Sends one command and returns its `result`; events read meanwhile
    /// are queued for [`Cdp::next_event`].
    pub(crate) async fn call(
        &mut self,
        session: Option<&str>,
        method: &str,
        params: Value,
    ) -> Result<Value, AttestError> {
        self.next_id += 1;
        let id = self.next_id;
        let mut command = json!({ "id": id, "method": method, "params": params });
        if let Some(session) = session {
            command["sessionId"] = json!(session);
        }
        self.socket
            .send(Message::text(command.to_string()))
            .await
            .map_err(|error| AttestError::Devtools(error.to_string()))?;
        loop {
            let message = self.read().await?;
            if message["id"] == id {
                if let Some(error) = message.get("error") {
                    return Err(AttestError::Devtools(format!("{method}: {error}")));
                }
                return Ok(message["result"].clone());
            }
            if message.get("method").is_some() {
                self.events.push_back(message);
            }
        }
    }

    /// The next event: a queued one first, else the next message read.
    async fn next_event(&mut self) -> Result<Value, AttestError> {
        if let Some(event) = self.events.pop_front() {
            return Ok(event);
        }
        loop {
            let message = self.read().await?;
            if message.get("method").is_some() {
                return Ok(message);
            }
        }
    }

    /// The next JSON message.
    async fn read(&mut self) -> Result<Value, AttestError> {
        loop {
            let frame = self
                .socket
                .next()
                .await
                .ok_or_else(|| AttestError::Devtools("connection closed".to_owned()))?
                .map_err(|error| AttestError::Devtools(error.to_string()))?;
            if let Message::Text(text) = frame {
                let message: Value = serde_json::from_str(text.as_str())
                    .map_err(|error| AttestError::Devtools(error.to_string()))?;
                if is_report_response(&message) {
                    self.reported = true;
                }
                return Ok(message);
            }
        }
    }
}

#[cfg(test)]
#[path = "attestor_tests.rs"]
mod attestor_tests;
