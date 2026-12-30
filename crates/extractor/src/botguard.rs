//! The `rustypipe-botguard` sidecar client (yt-sabr-4a).
//!
//! `rustypipe-botguard` is an EXTERNAL runtime component: a separate
//! binary the server calls to mint PO tokens. It is never a cargo
//! dependency and never runs in a viewer's browser. It is used only when
//! `[youtube.botguard] bin` names it — there is no auto-detection here
//! (and the rustypipe client is started with `no_botguard()` unless the
//! config enables it).
//!
//! CLI contract (API version 1):
//! * `--version` prints the app version plus a `rustypipe-botguard-api <N>`
//!   line.
//! * `--snapshot-file <PATH> -- <ident>...` prints one whitespace-
//!   separated token per identity, then optional `valid_until=<unix-secs>`
//!   and `from_snapshot=<bool>` fields.
//!
//! Tokens are secrets: this module never prints one. The only log line it
//! can ever emit (once per client, warn level, stderr like the server
//! logger) names the failure, never the binary's stdout.

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use model::streams::PoToken;
use time::OffsetDateTime;

use crate::extract_error::ExtractError;

/// Hard timeout on every call of the botguard binary (startup probe and
/// token mints alike). A hang must never wedge extraction: the caller
/// treats the timeout exactly like any other botguard failure.
pub const BOTGUARD_CALL_TIMEOUT: Duration = Duration::from_secs(10);

/// A token is refetched once `valid_until` (as reported by the binary) is
/// closer than this margin; refetching a few minutes early keeps a token
/// valid for the whole SABR session it seeds.
pub const BOTGUARD_TOKEN_REFRESH_MARGIN: Duration = Duration::from_secs(5 * 60);

/// Validity assumed when the binary omits `valid_until` (matches the
/// rustypipe client's own fallback).
pub const BOTGUARD_TOKEN_FALLBACK_VALIDITY: Duration = Duration::from_secs(12 * 60 * 60);

/// The version report of a botguard binary: the app version line and the
/// `rustypipe-botguard-api` protocol version it speaks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BotguardVersion {
    /// The first line of `--version` (the app version).
    pub app_version: String,
    /// The `rustypipe-botguard-api` protocol version.
    pub api_version: String,
}

impl std::fmt::Display for BotguardVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} (API {})", self.app_version, self.api_version)
    }
}

/// Where the botguard binary lives and where it keeps its snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BotguardConfig {
    /// Path to the `rustypipe-botguard` binary.
    pub bin: PathBuf,
    /// The snapshot file passed as `--snapshot-file`.
    pub snapshot_file: PathBuf,
}

/// One cached content PO token and the instant it stops being fresh.
struct CachedToken {
    token: PoToken,
    valid_until: OffsetDateTime,
}

/// A handle on the botguard binary that mints and caches content PO
/// tokens per video, refetching when the binary's `valid_until` nears.
#[derive(Clone)]
pub struct BotguardClient {
    config: Arc<BotguardConfig>,
    call_timeout: Duration,
    cache: Arc<Mutex<HashMap<String, CachedToken>>>,
    /// Whether the (single) failure warning has already been written.
    warned: Arc<AtomicBool>,
}

impl BotguardClient {
    /// A client for `config` using [`BOTGUARD_CALL_TIMEOUT`].
    #[must_use]
    pub fn new(config: BotguardConfig) -> Self {
        Self::with_call_timeout(config, BOTGUARD_CALL_TIMEOUT)
    }

    /// The same client with a different hard call timeout (tests).
    #[must_use]
    pub fn with_call_timeout(config: BotguardConfig, call_timeout: Duration) -> Self {
        Self {
            config: Arc::new(config),
            call_timeout,
            cache: Arc::new(Mutex::new(HashMap::new())),
            warned: Arc::new(AtomicBool::new(false)),
        }
    }

    /// The snapshot file this client passes to the binary.
    #[must_use]
    pub fn snapshot_file(&self) -> &std::path::Path {
        &self.config.snapshot_file
    }

    /// Runs `--version` and parses the app and API versions. Errors are
    /// [`ExtractError::Botguard`]; nothing from the binary other than the
    /// two version strings is ever surfaced.
    pub async fn version(&self) -> Result<BotguardVersion, ExtractError> {
        let output = self.run_raw(std::iter::once("--version")).await?;
        parse_version_report(&String::from_utf8_lossy(&output.stdout))
    }

    /// Requests one throwaway token: the check that the binary really
    /// works where Renard runs (a sandbox that forbids writable+executable
    /// memory, such as systemd's `MemoryDenyWriteExecute`, lets `--version`
    /// pass and crashes every token request). The token is dropped, never
    /// cached or shown. Also creates the snapshot file, so the first real
    /// request is fast.
    pub async fn self_test(&self) -> Result<(), ExtractError> {
        self.mint(&["renard-self-test"]).await.map(|_| ())
    }

    /// The same probe as [`BotguardClient::version`], blocking the calling
    /// thread (for the synchronous `check-config` command, which runs
    /// without a tokio runtime). Same hard timeout, same typed errors.
    pub fn version_blocking(&self) -> Result<BotguardVersion, ExtractError> {
        let mut child = std::process::Command::new(&self.config.bin)
            .arg("--version")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|source| botguard_error(&format!("could not run binary: {source}")))?;
        let deadline = std::time::Instant::now() + self.call_timeout;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => {
                    if std::time::Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(botguard_error(&format!(
                            "call timed out after {} s",
                            self.call_timeout.as_secs()
                        )));
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(source) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(botguard_error(&format!("wait failed: {source}")));
                }
            }
        };
        if !status.success() {
            return Err(botguard_error(&format!("binary failed (status {status})")));
        }
        let output = child
            .wait_with_output()
            .map_err(|source| botguard_error(&format!("could not read output: {source}")))?;
        parse_version_report(&String::from_utf8_lossy(&output.stdout))
    }

    /// The content PO token for `video_id`, from cache while the binary's
    /// `valid_until` keeps it fresh, minted fresh otherwise.
    pub async fn content_po_token(&self, video_id: &str) -> Result<PoToken, ExtractError> {
        if let Some(token) = self.cached(video_id) {
            return Ok(token);
        }
        let (tokens, valid_until) = self.mint(&[video_id]).await?;
        let token = tokens
            .into_iter()
            .next()
            .ok_or_else(|| botguard_error("botguard returned no token"))?;
        self.store(video_id, token.clone(), valid_until);
        Ok(token)
    }

    /// A newly minted content PO token for `video_id`, never from cache
    /// (web-1): a SABR session asks for one after YouTube refused the
    /// cached token mid-stream. The new token replaces the cached one.
    pub async fn fresh_content_po_token(&self, video_id: &str) -> Result<PoToken, ExtractError> {
        let (tokens, valid_until) = self.mint(&[video_id]).await?;
        let token = tokens
            .into_iter()
            .next()
            .ok_or_else(|| botguard_error("botguard returned no token"))?;
        self.store(video_id, token.clone(), valid_until);
        Ok(token)
    }

    /// The session PO token of a signed-in viewer: minted for the login's
    /// datasync ID (as rustypipe does for its own signed-in requests),
    /// cached like a content token. SABR sessions opened from a signed-in
    /// answer present this token.
    pub async fn session_po_token(&self, datasync_id: &str) -> Result<PoToken, ExtractError> {
        self.content_po_token(datasync_id).await
    }

    /// Writes `message` to stderr at warn level, at most once per client
    /// (a permanently broken sidecar must not spam the journal). Never
    /// includes token material or binary output beyond the error text.
    pub fn warn_once(&self, message: &str) {
        if self.warned.swap(true, Ordering::Relaxed) {
            return;
        }
        let timestamp = time::OffsetDateTime::now_utc()
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap_or_default();
        eprintln!("{timestamp} WARN botguard: {message}");
    }

    /// The cached token for `video_id`, unless `valid_until` minus
    /// [`BOTGUARD_TOKEN_REFRESH_MARGIN`] has passed.
    fn cached(&self, video_id: &str) -> Option<PoToken> {
        let cache = self.cache.lock().ok()?;
        let entry = cache.get(video_id)?;
        let margin = time::Duration::seconds(BOTGUARD_TOKEN_REFRESH_MARGIN.as_secs() as i64);
        let now = OffsetDateTime::now_utc();
        // Checked: `valid_until` comes from the binary's output, and a
        // value near the earliest representable date would overflow.
        let fresh_until = entry.valid_until.checked_sub(margin)?;
        (now < fresh_until).then(|| entry.token.clone())
    }

    /// Caches `token` for `video_id`, first dropping the tokens that have
    /// expired (one entry per video ever minted would otherwise stay for
    /// the life of the server).
    fn store(&self, video_id: &str, token: PoToken, valid_until: OffsetDateTime) {
        if let Ok(mut cache) = self.cache.lock() {
            let now = OffsetDateTime::now_utc();
            cache.retain(|_, entry| entry.valid_until > now);
            cache.insert(video_id.to_string(), CachedToken { token, valid_until });
        }
    }

    /// `--snapshot-file <path> -- <idents...>`, returning the tokens and
    /// the binary's reported validity.
    async fn mint(&self, idents: &[&str]) -> Result<(Vec<PoToken>, OffsetDateTime), ExtractError> {
        let snapshot = self.config.snapshot_file.to_string_lossy();
        let output = self
            .run_raw(
                ["--snapshot-file"]
                    .into_iter()
                    .chain(std::iter::once(snapshot.as_ref()))
                    .chain(std::iter::once("--"))
                    .chain(idents.iter().copied()),
            )
            .await?;
        let text = String::from_utf8_lossy(&output.stdout);
        let mut words = text.split_whitespace();
        let mut tokens = Vec::with_capacity(idents.len());
        for _ in 0..idents.len() {
            let word = words
                .next()
                .ok_or_else(|| botguard_error("botguard returned too few tokens"))?;
            tokens.push(PoToken::new(word));
        }
        let mut valid_until = None;
        for word in words {
            if let Some(value) = word.strip_prefix("valid_until=") {
                valid_until = value
                    .parse::<i64>()
                    .ok()
                    .and_then(|secs| OffsetDateTime::from_unix_timestamp(secs).ok());
            }
            // `from_snapshot=...` is parsed for completeness; it changes
            // nothing for us (the token is valid either way).
        }
        let valid_until = valid_until.unwrap_or_else(|| {
            let fallback =
                time::Duration::seconds(BOTGUARD_TOKEN_FALLBACK_VALIDITY.as_secs() as i64);
            OffsetDateTime::now_utc() + fallback
        });
        Ok((tokens, valid_until))
    }

    /// Runs the binary with `args`, killing it (via `kill_on_drop`) when
    /// the hard [`BotguardClient::call_timeout`] expires. The error text
    /// carries at most the tail of the binary's stderr, never stdout.
    async fn run_raw<'a>(
        &self,
        args: impl Iterator<Item = &'a str>,
    ) -> Result<std::process::Output, ExtractError> {
        let child = tokio::process::Command::new(&self.config.bin)
            .args(args)
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output();
        let output = match tokio::time::timeout(self.call_timeout, child).await {
            Err(_elapsed) => {
                return Err(botguard_error(&format!(
                    "call timed out after {} s",
                    self.call_timeout.as_secs()
                )));
            }
            Ok(Err(source)) => {
                return Err(botguard_error(&format!("could not run binary: {source}")));
            }
            Ok(Ok(output)) => output,
        };
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let tail = stderr.trim();
            let tail = last_chars(tail, 200);
            return Err(botguard_error(&format!(
                "binary failed (status {}): {tail}",
                output.status
            )));
        }
        Ok(output)
    }
}

/// The `rustypipe-botguard-api <N>` protocol version in `--version` text.
fn parse_api_version(text: &str) -> Option<String> {
    const PATTERN: &str = "rustypipe-botguard-api ";
    let start = text.find(PATTERN)? + PATTERN.len();
    let end = text[start..]
        .char_indices()
        .find(|(_, c)| !c.is_ascii_digit())
        .map_or(text.len(), |(i, _)| start + i);
    if end == start {
        return None;
    }
    Some(text[start..end].to_string())
}

/// Parses a botguard `--version` report into app + API versions.
fn parse_version_report(text: &str) -> Result<BotguardVersion, ExtractError> {
    let app_version = text
        .lines()
        .next()
        .filter(|line| !line.trim().is_empty())
        .map_or_else(|| "unknown".to_string(), |line| line.trim().to_string());
    let api_version = parse_api_version(text)
        .ok_or_else(|| botguard_error("no rustypipe-botguard-api version in --version output"))?;
    Ok(BotguardVersion {
        app_version,
        api_version,
    })
}

/// The one botguard failure error. The reason describes the failure
/// (missing binary, status, timeout); it never carries token material.
fn botguard_error(reason: &str) -> ExtractError {
    ExtractError::Botguard {
        reason: reason.to_string(),
    }
}

/// The end of `text`, at most `max` bytes, cut on a character boundary
/// (stderr is lossy UTF-8: a byte cut inside a character would panic).
fn last_chars(text: &str, max: usize) -> &str {
    let mut start = text.len().saturating_sub(max);
    while !text.is_char_boundary(start) {
        start += 1;
    }
    &text[start..]
}

#[cfg(test)]
#[path = "botguard_tests.rs"]
mod tests;
