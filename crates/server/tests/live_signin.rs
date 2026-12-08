//! Live sign-in checks with real (throwaway) accounts, run on a trusted
//! machine — never in CI or the cloud. They read the secrets from files in
//! `RUSTPIPED_SIGNIN_DIR` and skip (pass with a note) when it is not set:
//!
//! - `youtube-cookies.txt`: a cookies.txt export or a `Cookie` header of a
//!   signed-in YouTube account (the same text Settings accepts);
//! - `twitch-auth-token.txt`: the `auth-token` cookie of a Twitch account.
//!
//! Nothing here prints a secret: results are `SIGNIN` lines naming the
//! check, its outcome and non-secret detail (video ids, the Twitch login).
//! YouTube needs `RUSTPIPED_BOTGUARD_BIN` (signed-in fetches go through
//! botguard, as in production).

use std::path::PathBuf;

use extractor::{Extractor, RustyPipeExtractor};
use model::credentials::Credentials;
use model::video_id::VideoId;

/// Age-restricted videos (signed-out viewers get a login wall); the first
/// one that is walled anonymously is the test subject.
const AGE_WALLED: [&str; 4] = ["HtVdAasjOgU", "6SJNVb0GnPI", "Tq92D6wQ1mg", "07FYdnEawAQ"];
/// Twitch channels that are usually live.
const USUALLY_LIVE: [&str; 6] = [
    "lofigirl",
    "monstercat",
    "kaicenat",
    "xqc",
    "shroud",
    "summit1g",
];

fn report(check: &str, ok: bool, detail: &str) {
    println!("SIGNIN {{\"check\":\"{check}\",\"ok\":{ok},\"detail\":{detail:?}}}");
}

/// The secrets folder, or `None` (the check skips).
fn signin_dir() -> Option<PathBuf> {
    std::env::var_os("RUSTPIPED_SIGNIN_DIR")
        .map(PathBuf::from)
        .filter(|dir| dir.is_dir())
}

/// A secret file's text, or `None` when it is missing or empty.
fn secret(name: &str) -> Option<String> {
    let text = std::fs::read_to_string(signin_dir()?.join(name)).ok()?;
    let text = text.trim().to_owned();
    (!text.is_empty()).then_some(text)
}

#[tokio::test]
#[ignore = "network + a real YouTube account (RUSTPIPED_SIGNIN_DIR)"]
async fn net_signin_youtube_cookies_unlock_age_walled_videos() {
    let Some(raw) = secret("youtube-cookies.txt") else {
        report("youtube_cookies", true, "skipped: no youtube-cookies.txt");
        return;
    };
    let now = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_secs(),
    )
    .expect("time fits");
    let header = match api::normalize_cookie_input(&raw, now) {
        Ok(header) => header,
        Err(error) => {
            report(
                "youtube_cookies",
                false,
                &format!("the cookie file was refused: {error}"),
            );
            panic!("the cookie file was refused: {error}");
        }
    };
    let credentials = Credentials::from_cookie_header(header).expect("a cookie header");
    let bin = std::env::var_os("RUSTPIPED_BOTGUARD_BIN")
        .map(PathBuf::from)
        .expect("RUSTPIPED_BOTGUARD_BIN points at rustypipe-botguard");
    let storage = std::env::temp_dir().join(format!("rustpiped-signin-{}", std::process::id()));
    std::fs::create_dir_all(&storage).expect("storage dir");
    let config = extractor::BotguardConfig {
        bin,
        snapshot_file: storage.join("bg_snapshot.bin"),
    };
    let extractor =
        RustyPipeExtractor::with_botguard(&storage, config, extractor::SabrPlayerClient::Mweb)
            .expect("the botguard extractor starts");

    let mut subject = None;
    for id in AGE_WALLED {
        let video = VideoId::try_new(id).expect("a video id");
        match extractor.streams(&video).await {
            Err(error) if error.is_login_wall() => {
                subject = Some(video);
                break;
            }
            Err(error) => report(
                "youtube_anonymous",
                true,
                &format!("{id}: other error {error}"),
            ),
            Ok(_) => report(
                "youtube_anonymous",
                true,
                &format!("{id}: not walled anonymously"),
            ),
        }
    }
    let Some(video) = subject else {
        report(
            "youtube_cookies",
            true,
            "skipped: no candidate video is login-walled right now",
        );
        return;
    };
    match extractor
        .streams_with_credentials(&video, &credentials)
        .await
    {
        Ok(streams) => {
            let formats = streams.video_streams.len() + streams.audio_streams.len();
            let ok = formats > 0;
            report(
                "youtube_cookies",
                ok,
                &format!("{}: signed in, {formats} formats", video.as_str()),
            );
            assert!(ok, "the signed-in answer has formats");
        }
        Err(error) => {
            report(
                "youtube_cookies",
                false,
                &format!("{}: still refused signed in: {error}", video.as_str()),
            );
            panic!("the signed-in fetch failed: {error}");
        }
    }
}

#[tokio::test]
#[ignore = "network + a real Twitch account (RUSTPIPED_SIGNIN_DIR)"]
async fn net_signin_twitch_token_is_accepted() {
    let Some(raw) = secret("twitch-auth-token.txt") else {
        report("twitch_token", true, "skipped: no twitch-auth-token.txt");
        return;
    };
    let Some(token) = api::normalize_twitch_token(&raw) else {
        report(
            "twitch_token",
            false,
            "the token file holds no session token",
        );
        panic!("the token file holds no session token");
    };
    let twitch = api::TwitchSource::web();
    let login = match twitch.session_login(&token).await {
        Ok(Some(login)) => login,
        Ok(None) => {
            report(
                "twitch_token",
                false,
                "Twitch refused the token (expired or wrong)",
            );
            panic!("Twitch refused the token");
        }
        Err(error) => {
            report(
                "twitch_token",
                false,
                &format!("Twitch could not be asked: {error}"),
            );
            panic!("Twitch could not be asked: {error}");
        }
    };
    report("twitch_token", true, &format!("accepted as {login}"));

    for channel in USUALLY_LIVE {
        match twitch.playback_as(channel, Some(&token)).await {
            Ok(playback) => {
                let ok = !playback.master.is_empty();
                report(
                    "twitch_playback_as_viewer",
                    ok,
                    &format!("{channel}: playlist received as {login}"),
                );
                assert!(ok, "a master playlist");
                return;
            }
            Err(api::SourceError::Unavailable { reason }) if reason == api::SESSION_REJECTED => {
                report(
                    "twitch_playback_as_viewer",
                    false,
                    "the token was refused for playback",
                );
                panic!("the token was refused for playback");
            }
            Err(error) => report(
                "twitch_playback_as_viewer",
                true,
                &format!("{channel}: not playable now ({error})"),
            ),
        }
    }
    report(
        "twitch_playback_as_viewer",
        true,
        "skipped: none of the usual channels is live",
    );
}
