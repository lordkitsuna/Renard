//! The browser smoke test signed in (owner 12-27: "The anon route will be
//! bot blocked frequently"): serves the app in-process with the test
//! database and the real extractor (botguard, as in production), registers
//! a user whose YouTube session is the test login from
//! `RENARD_SIGNIN_DIR/youtube-cookies.txt`, then drives
//! `tests/browser/ui_smoke.cjs` with `--signed-in`, so every watch page is
//! fetched as that account. The guest run stays in `browser_smoke.rs`.
//!
//! Needs `RENARD_BROWSER_RUNNER`, `RENARD_BOTGUARD_BIN` and
//! `RENARD_SIGNIN_DIR` (docs/dev-environment.md); without the login file it
//! does not run (a note says so). Nothing here prints a secret.

mod common;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use db::TestDb;
use extractor::{CachedExtractor, RateLimitedExtractor, RustyPipeExtractor};
use server::app::app_with_database;
use server::server_config::ServerConfig;

/// The secret that derives the cookie sealing key; a test value.
const HASH_SECRET: &str = "test-secret";
/// The registered user.
const USER: &str = "smoke_user";

/// The login file's text, or `None` (the test does not run).
fn youtube_login() -> Option<String> {
    let dir = PathBuf::from(std::env::var_os("RENARD_SIGNIN_DIR")?);
    let text = std::fs::read_to_string(dir.join("youtube-cookies.txt")).ok()?;
    let text = text.trim().to_owned();
    (!text.is_empty()).then_some(text)
}

fn unix_now() -> i64 {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the clock is past 1970")
        .as_secs();
    i64::try_from(secs).expect("the time fits")
}

#[tokio::test]
#[ignore = "requires test database, a headless browser and a YouTube login"]
async fn net_browser_ui_smoke_signed_in() {
    let Some(raw_login) = youtube_login() else {
        eprintln!(
            "net_browser_ui_smoke_signed_in: NOT RUN (no RENARD_SIGNIN_DIR/youtube-cookies.txt)"
        );
        return;
    };
    let runner = std::env::var("RENARD_BROWSER_RUNNER")
        .expect("set RENARD_BROWSER_RUNNER to the browser runner script (docs/dev-environment.md)");
    assert!(
        std::path::Path::new(&runner).exists(),
        "browser runner not found at {runner} (set RENARD_BROWSER_RUNNER to override)"
    );
    let botguard = std::env::var("RENARD_BOTGUARD_BIN")
        .expect("set RENARD_BOTGUARD_BIN: signed-in fetches go through botguard");

    let test_db = TestDb::new().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a local port");
    let port = listener.local_addr().expect("the address").port();
    let base = format!("http://127.0.0.1:{port}");

    let root = std::env::temp_dir().join(format!("renard-smoke-signed-in-{}", std::process::id()));
    let data_dir = root.join("data");
    std::fs::create_dir_all(data_dir.join("rustypipe")).expect("the data dir is created");
    let config_path = root.join("config.toml");
    std::fs::write(
        &config_path,
        format!(
            "listen = \"127.0.0.1:{port}\"\npublic_url = \"{base}\"\ndata_dir = \"{}\"\n\
             [proxy]\nhash_secret = \"{HASH_SECRET}\"\n\
             [accounts]\nregistration_enabled = true\n\
             [youtube.botguard]\nbin = \"{botguard}\"\n",
            data_dir.display()
        ),
    )
    .expect("the config file is written");
    let config = ServerConfig::load(Some(&config_path)).expect("the config loads");
    let botguard_config = config.botguard_config().expect("botguard is configured");
    let inner = RustyPipeExtractor::with_botguard(
        &data_dir.join("rustypipe"),
        botguard_config,
        config.sabr_player_client(),
    )
    .expect("the botguard extractor starts");
    let extractor = Arc::new(CachedExtractor::new(
        RateLimitedExtractor::new(inner, config.rate_limit.to_rate_config()),
        config.cache.to_cache_config(),
    ));
    let router = app_with_database(
        &config,
        extractor,
        config.relay.to_relay_config(),
        Some(test_db.db().clone()),
    );

    common::accounts::register(router.clone(), USER).await;
    let user = test_db
        .db()
        .user_by_username(USER)
        .await
        .expect("the user lookup runs")
        .expect("the user exists");
    let header = api::normalize_cookie_input(&raw_login, unix_now())
        .unwrap_or_else(|error| panic!("the login file was refused: {error}"));
    let key = db::TokenKey::derive(HASH_SECRET, db::YOUTUBE_COOKIE_HASH_SECRET_DOMAIN);
    test_db
        .db()
        .upsert_youtube_cookie(&key, user.id, &header)
        .await
        .expect("the YouTube session is saved");

    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .expect("the server runs");
    });

    let password_file = root.join("password");
    std::fs::write(&password_file, "correct horse battery").expect("the password file");
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/browser/ui_smoke.cjs"
    );
    let output = tokio::time::timeout(
        Duration::from_secs(300),
        tokio::task::spawn_blocking({
            let password_file = password_file.clone();
            move || {
                Command::new(&runner)
                    .arg(script)
                    .arg(&base)
                    .arg("--signed-in")
                    .arg(USER)
                    .arg(&password_file)
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .output()
                    .expect("the browser runner is spawned")
            }
        }),
    )
    .await
    .expect("the signed-in smoke finishes within 5 minutes")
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
        "the signed-in smoke exited with {:?}",
        output.status.code()
    );
}
