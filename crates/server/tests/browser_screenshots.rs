//! Screenshots of the signed-in web UI for a visual review (12-09; not a
//! check): serves the app in-process with the test database and the stub
//! extractor, registers a user with one saved playlist, then runs
//! `tests/browser/screenshots.cjs --set account`. The PNGs go to
//! `RENARD_SHOTS_DIR` (default: a temp folder, printed);
//! `RENARD_SHOTS_SCHEME=dark` shoots the dark scheme. Run it on
//! purpose:
//! `cargo test -p server --test browser_screenshots -- --ignored --nocapture`.

mod common;

use std::net::SocketAddr;
use std::process::{Command, Stdio};
use std::time::Duration;

use db::TestDb;
use relay::RelayConfig;
use serde_json::json;
use server::app::app_with_database;
use server::server_config::ServerConfig;

#[tokio::test]
#[ignore = "screenshots for a visual review; needs the test database and a headless browser"]
async fn net_browser_screenshots_account() {
    let test_db = TestDb::new().await;
    let mut config = ServerConfig::default();
    config.accounts.registration_enabled = true;
    let router = app_with_database(
        &config,
        common::StubExtractor,
        RelayConfig::default(),
        Some(test_db.db().clone()),
    );
    let token = common::accounts::register(router.clone(), "reviewer").await;
    let (_, created) = common::accounts::post(
        router.clone(),
        "/user/playlists/create",
        r#"{"name": "Watch later"}"#,
        Some(&token),
    )
    .await;
    if let Some(list) = created["playlistId"].as_str() {
        let body = json!({"playlistId": list, "videoId": common::WATCHABLE_VIDEO}).to_string();
        common::accounts::post(router.clone(), "/user/playlists/add", &body, Some(&token)).await;
    }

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

    let root = std::env::temp_dir().join(format!("renard-shots-{}", std::process::id()));
    std::fs::create_dir_all(&root).expect("the temp dir is created");
    let password_file = root.join("password");
    std::fs::write(&password_file, "correct horse battery").expect("the password file");
    let out = std::env::var("RENARD_SHOTS_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| root.join("shots"));
    eprintln!("screenshots go to {}", out.display());
    let scheme = std::env::var("RENARD_SHOTS_SCHEME").unwrap_or_else(|_| "light".to_owned());

    let runner = std::env::var("RENARD_BROWSER_RUNNER")
        .expect("set RENARD_BROWSER_RUNNER to the browser runner script (docs/dev-environment.md)");
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/browser/screenshots.cjs"
    );
    let output = tokio::time::timeout(
        Duration::from_secs(180),
        tokio::task::spawn_blocking(move || {
            Command::new(&runner)
                .arg(script)
                .arg(&base)
                .arg(&out)
                .arg("--set")
                .arg("account")
                .arg("--login")
                .arg("reviewer")
                .arg(&password_file)
                .arg("--scheme")
                .arg(&scheme)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .output()
                .expect("the browser runner is spawned")
        }),
    )
    .await
    .expect("the screenshots finish in time")
    .expect("the runner task joins");
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        eprintln!("{line}");
    }
    for line in String::from_utf8_lossy(&output.stderr).lines() {
        eprintln!("{line}");
    }
    server.abort();
    std::fs::remove_file(root.join("password")).ok();
    test_db.drop_schema().await;
    assert!(output.status.success(), "the screenshot script failed");
}
