//! Live check of the session keeper (sabr-web-1) with a real (throwaway)
//! account, on a trusted machine only. Needs `RENARD_SIGNIN_DIR` with
//! `youtube-cookies.txt` (as `live_signin.rs`), `RENARD_CHROMIUM_BIN` and
//! `RENARD_BOTGUARD_BIN`; `RENARD_XVFB_BIN` runs Chromium headful (the
//! production setup). Skips (passes with a note) without them.
//!
//! The keeper takes the saved session over, its browser renews the
//! cookies, and a signed-in player request with the RENEWED cookies must
//! work. The renewal makes the file's copy stale, so the renewed cookies
//! are written back to `youtube-cookies.txt` (as a `Cookie` header) for
//! the next run. Nothing is printed but outcomes and cookie counts.

use std::path::PathBuf;
use std::time::Duration;

use extractor::{Extractor as _, KeptSession, RustyPipeExtractor, SessionKeeper};
use model::credentials::Credentials;
use model::video_id::VideoId;

/// The public video the cookie test in Settings plays ("Me at the zoo").
const TEST_VIDEO: &str = "jNQXAC9IVRw";
/// How long the browser gets to renew the session (it renewed within a
/// second of loading the page, 2026-12-24).
const RENEW_BUDGET: Duration = Duration::from_secs(120);

fn report(check: &str, ok: bool, detail: &str) {
    println!("KEEPER {{\"check\":\"{check}\",\"ok\":{ok},\"detail\":{detail:?}}}");
}

#[tokio::test]
#[ignore = "network + Chromium + a real YouTube account (RENARD_SIGNIN_DIR)"]
async fn net_signin_keeper_renews_a_saved_session() {
    let Some(dir) = std::env::var_os("RENARD_SIGNIN_DIR")
        .map(PathBuf::from)
        .filter(|dir| dir.is_dir())
    else {
        report("keeper", true, "skipped: no RENARD_SIGNIN_DIR");
        return;
    };
    let file = dir.join("youtube-cookies.txt");
    let Some(raw) = std::fs::read_to_string(&file)
        .ok()
        .filter(|text| !text.trim().is_empty())
    else {
        report("keeper", true, "skipped: no youtube-cookies.txt");
        return;
    };
    let Some(chromium) = std::env::var_os("RENARD_CHROMIUM_BIN").map(PathBuf::from) else {
        report("keeper", true, "skipped: no RENARD_CHROMIUM_BIN");
        return;
    };
    let now = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_secs(),
    )
    .expect("time fits");
    let seed = api::normalize_cookie_input(&raw, now).expect("the cookie file is accepted");
    let work = std::env::temp_dir().join(format!("renard-keeper-{}", std::process::id()));
    let xvfb = std::env::var_os("RENARD_XVFB_BIN").map(PathBuf::from);
    let keeper = SessionKeeper::new(chromium, xvfb, work.join("keeper"));
    keeper
        .hold("net", &seed)
        .await
        .expect("the keeper takes the session");

    let deadline = tokio::time::Instant::now() + RENEW_BUDGET;
    let renewed = loop {
        match keeper.cookie("net").await.expect("the keeper answers") {
            Some(KeptSession::Cookie(cookie)) if cookie != seed => break cookie,
            Some(KeptSession::Cookie(_)) => {}
            Some(KeptSession::SignedOut) => {
                report("keeper_renews", false, "the session was signed out");
                panic!("the kept session was signed out");
            }
            None => panic!("the keeper lost the session"),
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the browser did not renew the session within {RENEW_BUDGET:?}"
        );
        tokio::time::sleep(Duration::from_secs(5)).await;
    };
    report(
        "keeper_renews",
        true,
        &format!("{} cookies after renewal", renewed.split("; ").count()),
    );
    std::fs::write(&file, &renewed).expect("the renewed cookies are written back");

    let bin = std::env::var_os("RENARD_BOTGUARD_BIN")
        .map(PathBuf::from)
        .expect("RENARD_BOTGUARD_BIN points at rustypipe-botguard");
    let config = extractor::BotguardConfig {
        bin,
        snapshot_file: work.join("bg_snapshot.bin"),
    };
    let extractor =
        RustyPipeExtractor::with_botguard(&work, config, extractor::SabrPlayerClient::Mweb)
            .expect("the botguard extractor starts");
    let credentials = Credentials::from_cookie_header(renewed).expect("a cookie header");
    let video = VideoId::try_new(TEST_VIDEO).expect("a video id");
    let streams = extractor
        .streams_with_credentials(&video, &credentials)
        .await
        .expect("a signed-in request with the renewed cookies works");
    report(
        "keeper_cookie_signs_in",
        true,
        &format!(
            "{TEST_VIDEO}: {} video streams, SABR url {}",
            streams.video_streams.len(),
            streams.server_abr_streaming_url.is_some()
        ),
    );
    keeper.release("net").await;
    let _ = std::fs::remove_dir_all(&work);
}
