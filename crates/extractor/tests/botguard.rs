//! Offline tests for the botguard sidecar plumbing (yt-sabr-4a), driven
//! by the fake botguard in `tests/fixtures/fake-botguard` (a shell script
//! speaking the API-1 CLI contract). No network, no real binary.

use std::path::{Path, PathBuf};
use std::time::Duration;

use extractor::{BotguardClient, BotguardConfig, ExtractError};

fn fake_bin() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/fake-botguard")
        .canonicalize()
        .expect("fake botguard fixture exists and is executable")
}

/// A scratch dir per test (removed at drop) holding the snapshot file and
/// the fixture's call-marker.
struct Scratch {
    dir: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("rustpiped-fake-botguard-{name}"));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).expect("scratch dir");
        Self { dir }
    }

    fn config(&self) -> BotguardConfig {
        BotguardConfig {
            bin: fake_bin(),
            snapshot_file: self.dir.join("bg_snapshot.bin"),
        }
    }

    /// Calls recorded by the fixture so far (one line per call).
    fn calls(&self) -> String {
        let marker = format!("{}.calls", self.config().snapshot_file.display());
        std::fs::read_to_string(marker).unwrap_or_default()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.dir).ok();
    }
}

#[tokio::test]
async fn version_probe_reports_app_and_api_versions() {
    let scratch = Scratch::new("version");
    let client = BotguardClient::new(scratch.config());
    let version = client.version().await.expect("fake answers");
    assert_eq!(version.app_version, "fake-botguard 9.9.9-test");
    assert_eq!(version.api_version, "1");
    assert_eq!(
        version.to_string(),
        "fake-botguard 9.9.9-test (API 1)",
        "the report line carries app + API versions"
    );
    assert!(
        !version.to_string().contains("FAKETOKEN"),
        "the report never carries a token"
    );
}

#[test]
fn version_probe_blocking_matches_async() {
    let scratch = Scratch::new("version-blocking");
    let client = BotguardClient::new(scratch.config());
    let version = client.version_blocking().expect("fake answers");
    assert_eq!(version.app_version, "fake-botguard 9.9.9-test");
    assert_eq!(version.api_version, "1");
}

#[tokio::test]
async fn content_token_is_minted_parsed_and_cached() {
    let scratch = Scratch::new("cache");
    let client = BotguardClient::new(scratch.config());
    let token = client.content_po_token("vid123").await.expect("mints");
    assert_eq!(token.expose(), "FAKETOKEN-vid123");
    // Second call within the validity window: served from cache, so the
    // binary ran exactly once and the snapshot path was passed.
    let again = client.content_po_token("vid123").await.expect("cached");
    assert_eq!(again.expose(), "FAKETOKEN-vid123");
    let calls = scratch.calls();
    assert_eq!(
        calls.matches("idents=vid123").count(),
        1,
        "the token must be cached until near valid_until, calls: {calls}"
    );
    assert!(
        calls.contains(&format!(
            "snapshot={}",
            scratch.config().snapshot_file.display()
        )),
        "the configured snapshot file is passed to the binary: {calls}"
    );
}

#[tokio::test]
async fn different_videos_mint_different_content_tokens() {
    let scratch = Scratch::new("per-video");
    let client = BotguardClient::new(scratch.config());
    let a = client.content_po_token("vidA").await.expect("mints A");
    let b = client.content_po_token("vidB").await.expect("mints B");
    assert_eq!(a.expose(), "FAKETOKEN-vidA");
    assert_eq!(b.expose(), "FAKETOKEN-vidB");
}

#[tokio::test]
async fn missing_binary_fails_typed() {
    let scratch = Scratch::new("missing");
    let config = BotguardConfig {
        bin: scratch.dir.join("definitely-not-installed"),
        snapshot_file: scratch.dir.join("bg_snapshot.bin"),
    };
    let client = BotguardClient::new(config);
    let error = client
        .content_po_token("vid123")
        .await
        .expect_err("a missing binary cannot mint");
    match error {
        ExtractError::Botguard { reason } => {
            assert!(reason.contains("could not run binary"), "reason: {reason}");
        }
        other => panic!("expected ExtractError::Botguard, got {other:?}"),
    }
}

#[tokio::test]
async fn failing_binary_fails_typed_without_leaking_stdout() {
    let scratch = Scratch::new("fail");
    let client = BotguardClient::new(scratch.config());
    let error = client
        .content_po_token("FAIL")
        .await
        .expect_err("the fixture fails on ident FAIL");
    match error {
        ExtractError::Botguard { reason } => {
            assert!(reason.contains("simulated failure"), "reason: {reason}");
            assert!(!reason.contains("FAKETOKEN"), "a token leaks: {reason}");
        }
        other => panic!("expected ExtractError::Botguard, got {other:?}"),
    }
}

#[tokio::test]
async fn hanging_binary_hits_the_hard_timeout() {
    let scratch = Scratch::new("hang");
    let client = BotguardClient::with_call_timeout(scratch.config(), Duration::from_millis(300));
    let started = std::time::Instant::now();
    let error = client
        .content_po_token("HANG")
        .await
        .expect_err("the fixture hangs on ident HANG");
    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_secs(5),
        "the hard timeout must cut the hang short, took {elapsed:?}"
    );
    match error {
        ExtractError::Botguard { reason } => {
            assert!(reason.contains("timed out"), "reason: {reason}");
        }
        other => panic!("expected ExtractError::Botguard, got {other:?}"),
    }
}

/// A Streams payload carrying a token serializes without it and prints
/// without it (the model-level redaction test covers serialization; this
/// pins the extractor-facing API surface too).
#[test]
fn tokens_stay_out_of_printed_forms() {
    let token = model::streams::PoToken::new("FAKETOKEN-secretvideo");
    assert_eq!(format!("{token:?}"), "PoToken(<redacted>)");
    let error = ExtractError::Botguard {
        reason: "binary failed".to_string(),
    };
    assert!(!error.to_string().contains("FAKETOKEN"));
}
