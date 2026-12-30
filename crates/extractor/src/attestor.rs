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
//! The browser is driven over the DevTools protocol (a pipe only Renard
//! holds, [`crate::cdp`]) with a throwaway profile that is deleted after
//! each run. The refresh runs only while guests use SABR (decisions-f):
//! with no guest SABR use in the last hour no browser is started. Nothing
//! here logs the visitor data.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::sync::Notify;

use crate::browser::Browser;
use crate::cdp::Cdp;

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

/// The refresh runs only while a guest used SABR within this time
/// (decisions-f): an idle server starts no browser.
pub const GUEST_IDLE: Duration = Duration::from_secs(60 * 60);

/// Whether a guest SABR use at `last` is recent enough at `now` for the
/// refresh to run.
#[must_use]
pub fn guest_sabr_recent(last: Option<Instant>, now: Instant) -> bool {
    last.is_some_and(|at| now.saturating_duration_since(at) < GUEST_IDLE)
}

/// An attested visitor is not used after this age (trust was gone at 41
/// minutes in the measurements; a missed refresh must not hand out a
/// visitor that is already refused).
pub const MAX_AGE: Duration = Duration::from_secs(25 * 60);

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
    /// Chromium exited or never answered on its DevTools pipe.
    #[error("chromium did not answer on its DevTools pipe")]
    NoDevtools,
    /// The DevTools connection or a command failed.
    #[error("DevTools: {0}")]
    Devtools(String),
    /// A DevTools command got no answer within 30 seconds: the browser is
    /// taken as hung.
    #[error("DevTools: {0} got no answer within 30 s")]
    DevtoolsTimeout(String),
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
    /// The last time a guest wanted web-client SABR.
    last_guest_sabr: Mutex<Option<Instant>>,
    /// Wakes an idle refresh when a guest wants SABR.
    guest_sabr: Notify,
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
                last_guest_sabr: Mutex::new(None),
                guest_sabr: Notify::new(),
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

    /// Notes that a guest wants web-client SABR now (the API calls it for
    /// every guest SABR manifest and open). The refresh runs while such a
    /// use is younger than [`GUEST_IDLE`]; an idle refresh starts at once.
    pub fn note_guest_sabr(&self) {
        if let Ok(mut last) = self.inner.last_guest_sabr.lock() {
            *last = Some(Instant::now());
        }
        self.inner.guest_sabr.notify_one();
    }

    /// Whether a guest used SABR within [`GUEST_IDLE`].
    fn guests_active(&self) -> bool {
        let last = self
            .inner
            .last_guest_sabr
            .lock()
            .ok()
            .and_then(|last| *last);
        guest_sabr_recent(last, Instant::now())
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

    /// Attests every [`REFRESH_INTERVAL`] (after failures: [`retry_wait`],
    /// growing with each one in a row; after a bot check:
    /// [`BLOCKED_INTERVAL`]) for as long as the runtime lives, but only
    /// while a guest used SABR within [`GUEST_IDLE`]
    /// ([`Attestor::note_guest_sabr`] wakes it; nothing runs before the
    /// first such use), and holds off while [`Attestor::note_bot_check`]
    /// paused it. `report` sees every result (the server logs them; this
    /// crate has no logger).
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
                if !attestor.guests_active() {
                    attestor.inner.guest_sabr.notified().await;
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

/// The attestor's own use of the DevTools client.
impl Cdp {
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
        let mut reported = false;
        while !(trusted && reported) {
            let event = self.next_event().await?;
            reported |= is_report_response(&event);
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
}

#[cfg(test)]
#[path = "attestor_tests.rs"]
mod attestor_tests;
