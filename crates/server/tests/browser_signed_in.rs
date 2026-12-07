//! Signed-in browser check of the web UI's form flows (2026-12-06): serves
//! the app in-process with the test database and the stub extractor on a
//! free local port, registers a user, then drives headless Chromium via
//! `tests/browser/signed_in_check.cjs` through sign-in, "Save to playlist"
//! on the watch page (an htmx swap under the real CSP), the playlists
//! pages and a subscription group. No YouTube traffic: the stub answers
//! the watch page. The Playwright runner defaults to
//! `/work/.browser-tools/run.sh` and is overridable with
//! `RUSTPIPED_BROWSER_RUNNER`.

mod common;

use std::net::SocketAddr;
use std::process::{Command, Stdio};
use std::time::Duration;

use db::TestDb;
use relay::RelayConfig;
use server::app::app_with_database;
use server::server_config::ServerConfig;

#[tokio::test]
#[ignore = "requires test database and a headless browser"]
async fn net_browser_signed_in_flows() {
    let test_db = TestDb::new().await;
    let mut config = ServerConfig::default();
    config.accounts.registration_enabled = true;
    let router = app_with_database(
        &config,
        common::StubExtractor,
        RelayConfig::default(),
        Some(test_db.db().clone()),
    );
    common::accounts::register(router.clone(), "smoke_user").await;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a local port");
    let base = format!("http://{}", listener.local_addr().expect("the address"));
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .expect("the server runs");
    });

    let root = std::env::temp_dir().join(format!("rustpiped-signed-in-{}", std::process::id()));
    std::fs::create_dir_all(&root).expect("the temp dir is created");
    let password_file = root.join("password");
    std::fs::write(&password_file, "correct horse battery").expect("the password file");

    let runner = std::env::var("RUSTPIPED_BROWSER_RUNNER")
        .unwrap_or_else(|_| "/work/.browser-tools/run.sh".to_string());
    assert!(
        std::path::Path::new(&runner).exists(),
        "browser runner not found at {runner} (set RUSTPIPED_BROWSER_RUNNER to override)"
    );
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/browser/signed_in_check.cjs"
    );
    let video = common::WATCHABLE_VIDEO.to_owned();
    let title = common::WATCHABLE_TITLE.to_owned();
    let output = tokio::time::timeout(
        Duration::from_secs(180),
        tokio::task::spawn_blocking(move || {
            Command::new(&runner)
                .arg(script)
                .arg(&base)
                .arg("smoke_user")
                .arg(&password_file)
                .arg(&video)
                .arg(&title)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .output()
                .expect("the browser runner is spawned")
        }),
    )
    .await
    .expect("the browser check finishes in time")
    .expect("the runner task joins");
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        eprintln!("{line}");
    }
    for line in String::from_utf8_lossy(&output.stderr).lines() {
        eprintln!("{line}");
    }
    server.abort();
    std::fs::remove_dir_all(&root).ok();
    test_db.drop_schema().await;
    assert!(
        output.status.success(),
        "the signed-in browser check exited with {:?}",
        output.status.code()
    );
}
