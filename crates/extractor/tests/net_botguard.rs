//! Live botguard tests (yt-sabr-4b runs these; kept `#[ignore]` here).
//!
//! They need the real `rustypipe-botguard` binary, which is NEVER down-
//! loaded or installed by the test suite. Point `RUSTPIPED_BOTGUARD_BIN`
//! at it to run; without it these tests FAIL loudly on purpose — an
//! ignored test that quietly passes without the binary would prove
//! nothing. Run with:
//!   RUSTPIPED_BOTGUARD_BIN=/path/to/rustypipe-botguard \
//!     cargo test -p extractor --test net_botguard -- --ignored

use std::path::PathBuf;

use extractor::{BotguardClient, BotguardConfig, ExtractError, Extractor};

/// The configured binary, or a loud failure naming the env var.
fn botguard() -> (BotguardClient, tempfile_shim::Dir) {
    let Some(bin) = std::env::var_os("RUSTPIPED_BOTGUARD_BIN").map(PathBuf::from) else {
        panic!(
            "botguard not configured: set RUSTPIPED_BOTGUARD_BIN to the rustypipe-botguard binary"
        );
    };
    if !bin.exists() {
        panic!("botguard not configured: {bin:?} does not exist");
    }
    let dir = tempfile_shim::Dir::new("net-botguard");
    let client = BotguardClient::new(BotguardConfig {
        bin,
        snapshot_file: dir.path.join("bg_snapshot.bin"),
    });
    (client, dir)
}

/// Minimal scratch dir (no extra dev-dependency needed).
mod tempfile_shim {
    pub struct Dir {
        pub path: std::path::PathBuf,
    }
    impl Dir {
        pub fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("rustpiped-{}-{}", name, std::process::id()));
            std::fs::create_dir_all(&path).expect("scratch dir");
            Self { path }
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.path).ok();
        }
    }
}

#[tokio::test]
#[ignore = "live botguard run (yt-sabr-4b): needs the real binary"]
async fn net_botguard_version_probe() {
    let (client, _dir) = botguard();
    let version = client.version().await.expect("binary answers");
    assert!(!version.api_version.is_empty());
    assert!(!version.app_version.is_empty());
}

#[tokio::test]
#[ignore = "live botguard run (yt-sabr-4b): needs the real binary"]
async fn net_botguard_mints_a_content_token() {
    let (client, _dir) = botguard();
    let token = client
        .content_po_token("dQw4w9WgXcQ")
        .await
        .expect("real binary mints a content token");
    assert!(!token.expose().is_empty(), "token must be non-empty");
    // The Debug form must stay redacted even for a live token.
    assert_eq!(format!("{token:?}"), "PoToken(<redacted>)");
    let cached = client
        .content_po_token("dQw4w9WgXcQ")
        .await
        .expect("cached token");
    assert_eq!(
        cached.expose(),
        token.expose(),
        "cache serves the same token"
    );
}

#[tokio::test]
#[ignore = "live botguard run (yt-sabr-4b): needs the real binary"]
async fn net_botguard_sabr_player_path_mints_a_token() {
    // End-to-end: the extractor with botguard on produces Streams whose
    // po_token is set (needs network for the player response too).
    let bin = std::env::var_os("RUSTPIPED_BOTGUARD_BIN").map(PathBuf::from);
    let Some(bin) = bin else {
        panic!(
            "botguard not configured: set RUSTPIPED_BOTGUARD_BIN to the rustypipe-botguard binary"
        );
    };
    let dir = tempfile_shim::Dir::new("net-botguard-extractor");
    let extractor = extractor::RustyPipeExtractor::with_botguard(
        &dir.path,
        BotguardConfig {
            bin,
            snapshot_file: dir.path.join("bg_snapshot.bin"),
        },
        extractor::SabrPlayerClient::Mweb,
    )
    .expect("extractor with botguard builds");
    let id = model::video_id::VideoId::try_new("dQw4w9WgXcQ").expect("valid id");
    let streams = extractor
        .streams_fresh(&id)
        .await
        .expect("fresh SABR player response");
    assert!(
        streams.server_abr_streaming_url.is_some(),
        "the MWEB player response must carry a SABR URL for 4b to proceed"
    );
    let token = streams
        .po_token
        .as_ref()
        .expect("botguard mints a content token");
    assert!(!token.expose().is_empty());
    let debug = format!("{streams:?}");
    assert!(
        !debug.contains(token.expose()),
        "Streams Debug must never print the token"
    );
    let _ = ExtractError::Botguard {
        reason: String::new(),
    };
}

#[tokio::test]
#[ignore = "live botguard run (yt-sabr-4b): needs the real binary"]
async fn net_botguard_plain_streams_still_work() {
    // Turning botguard on must never break the ordinary /streams path
    // (rustypipe reorders its player clients when botguard is present).
    let Some(bin) = std::env::var_os("RUSTPIPED_BOTGUARD_BIN").map(PathBuf::from) else {
        panic!(
            "botguard not configured: set RUSTPIPED_BOTGUARD_BIN to the rustypipe-botguard binary"
        );
    };
    let dir = tempfile_shim::Dir::new("net-botguard-plain");
    let extractor = extractor::RustyPipeExtractor::with_botguard(
        &dir.path,
        BotguardConfig {
            bin,
            snapshot_file: dir.path.join("bg_snapshot.bin"),
        },
        extractor::SabrPlayerClient::Mweb,
    )
    .expect("extractor with botguard builds");
    let id = model::video_id::VideoId::try_new("dQw4w9WgXcQ").expect("valid id");
    let streams = extractor
        .streams(&id)
        .await
        .expect("plain streams still extract with botguard on");
    assert!(
        !streams.video_streams.is_empty(),
        "plain streams carry video formats"
    );
}
