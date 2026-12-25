//! Live end-to-end check of signed-in-first playback (sabr-web-4) with a
//! real (throwaway) account, on a trusted machine only. Serves the app
//! in-process with the test database, the real extractor (botguard, no
//! attestor, `prefer_sabr` off) and the session keeper; a user saves the
//! cookies from `RENARD_SIGNIN_DIR/youtube-cookies.txt` through the API.
//! Only the kept signed-in path can then make `/x/dash` a SABR manifest,
//! so getting one proves it; its first segments must load. Then the
//! keeper's write-back must store a renewed cookie (within
//! `KEEP_INTERVAL`), which is written back to the file for the next run.
//!
//! Needs the test database, `RENARD_CHROMIUM_BIN`, `RENARD_BOTGUARD_BIN`
//! (and `RENARD_XVFB_BIN` for the production setup). Skips without the
//! sign-in folder or Chromium. Prints outcomes only, never a cookie.

mod common;

use std::path::PathBuf;
use std::time::Duration;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use db::TestDb;
use extractor::RustyPipeExtractor;
use relay::RelayConfig;
use server::app::app_with_database;
use server::server_config::ServerConfig;
use tower::ServiceExt;

/// An ordinary public video (the SABR control of `live_signin.rs`).
const VIDEO: &str = "dQw4w9WgXcQ";
/// The test instance's secret (the cookie sealing key derives from it).
const SECRET: &str = "live-keeper-playback-secret";

fn report(check: &str, ok: bool, detail: &str) {
    println!("KEEPER {{\"check\":\"{check}\",\"ok\":{ok},\"detail\":{detail:?}}}");
}

/// One request through the router: status and body (up to 8 MiB).
async fn send(
    router: &Router,
    method: &str,
    path: &str,
    token: &str,
    body: String,
) -> (StatusCode, Vec<u8>) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::AUTHORIZATION, token)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))
        .expect("the request builds");
    let response = router
        .clone()
        .oneshot(request)
        .await
        .expect("the request is answered");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 8 << 20)
        .await
        .expect("the body reads");
    (status, bytes.to_vec())
}

/// The first `count` `/proxy/sabr/` paths in a manifest, as router paths.
fn sabr_paths(mpd: &str, count: usize) -> Vec<String> {
    mpd.split('"')
        .filter_map(|part| {
            part.find("/proxy/sabr/")
                .map(|at| part[at..].replace("&amp;", "&"))
        })
        .take(count)
        .collect()
}

#[tokio::test]
#[ignore = "test database + network + Chromium + a real YouTube account"]
async fn net_signin_kept_session_plays_every_video_signed_in() {
    let Some(file) = std::env::var_os("RENARD_SIGNIN_DIR")
        .map(|dir| PathBuf::from(dir).join("youtube-cookies.txt"))
        .filter(|file| file.is_file())
    else {
        report(
            "kept_playback",
            true,
            "skipped: no RENARD_SIGNIN_DIR cookie file",
        );
        return;
    };
    let Some(chromium) = std::env::var("RENARD_CHROMIUM_BIN").ok() else {
        report("kept_playback", true, "skipped: no RENARD_CHROMIUM_BIN");
        return;
    };
    let raw = std::fs::read_to_string(&file).expect("the cookie file reads");
    let bin = std::env::var_os("RENARD_BOTGUARD_BIN")
        .map(PathBuf::from)
        .expect("RENARD_BOTGUARD_BIN points at rustypipe-botguard");
    let work = std::env::temp_dir().join(format!("renard-kept-{}", std::process::id()));
    std::fs::create_dir_all(&work).expect("work dir");

    let test_db = TestDb::new().await;
    let mut config = ServerConfig::default();
    config.accounts.registration_enabled = true;
    config.proxy.hash_secret = Some(SECRET.to_owned());
    config.data_dir = work.display().to_string();
    config.youtube.keeper.chromium = Some(chromium);
    config.youtube.keeper.xvfb = std::env::var("RENARD_XVFB_BIN").ok();
    assert!(
        !config.proxy.sabr.prefer,
        "the guest path must not pick SABR"
    );
    let extractor = RustyPipeExtractor::with_botguard(
        &work,
        extractor::BotguardConfig {
            bin,
            snapshot_file: work.join("bg_snapshot.bin"),
        },
        extractor::SabrPlayerClient::Mweb,
    )
    .expect("the botguard extractor starts");
    let router = app_with_database(
        &config,
        extractor,
        RelayConfig::default(),
        Some(test_db.db().clone()),
    );
    let token = common::accounts::register(router.clone(), "kept_viewer").await;
    let (status, _) = send(
        &router,
        "PUT",
        "/x/youtube/cookies",
        &token,
        serde_json::json!({ "cookies": raw }).to_string(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the cookies are saved");

    let (status, body) = send(
        &router,
        "GET",
        &format!("/x/dash/{VIDEO}.mpd"),
        &token,
        String::new(),
    )
    .await;
    let mpd = String::from_utf8_lossy(&body).into_owned();
    let paths = sabr_paths(&mpd, 3);
    let sabr = status == StatusCode::OK && !paths.is_empty();
    report(
        "kept_manifest_is_sabr",
        sabr,
        &format!(
            "status {status}, {} SABR URLs",
            sabr_paths(&mpd, usize::MAX).len()
        ),
    );
    assert!(sabr, "the kept viewer gets a SABR manifest");
    for path in &paths {
        let (status, body) = send(&router, "GET", path, &token, String::new()).await;
        assert_eq!(status, StatusCode::OK, "a SABR segment loads");
        assert!(!body.is_empty(), "the segment has bytes");
    }
    report(
        "kept_segments_load",
        true,
        &format!("{} segments", paths.len()),
    );

    // The write-back: the database copy must change within KEEP_INTERVAL.
    let key = db::TokenKey::derive(SECRET, db::YOUTUBE_COOKIE_HASH_SECRET_DOMAIN);
    let users = test_db.db().youtube_cookie_users().await.expect("listed");
    let user = *users.first().expect("the viewer has a cookie");
    let saved = test_db
        .db()
        .youtube_cookie(&key, user)
        .await
        .expect("read")
        .expect("stored");
    let saved = saved.expose().to_owned();
    let deadline = tokio::time::Instant::now() + api::KEEP_INTERVAL + Duration::from_secs(60);
    let renewed = loop {
        tokio::time::sleep(Duration::from_secs(15)).await;
        let now = test_db
            .db()
            .youtube_cookie(&key, user)
            .await
            .expect("read")
            .expect("stored");
        if now.expose() != saved {
            break now.expose().to_owned();
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the keeper wrote no renewed cookie back"
        );
    };
    std::fs::write(&file, &renewed).expect("the renewed cookies are written back");
    report("keeper_writes_back", true, "the stored cookie was renewed");
    let _ = std::fs::remove_dir_all(&work);
}
