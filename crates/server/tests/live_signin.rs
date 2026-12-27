//! Live sign-in checks with real (throwaway) accounts, run on a trusted
//! machine — never in CI or the cloud. They read the secrets from files in
//! `RENARD_SIGNIN_DIR` and skip (pass with a note) when it is not set:
//!
//! - `youtube-cookies.txt`: a cookies.txt export or a `Cookie` header of a
//!   signed-in YouTube account (the same text Settings accepts);
//! - `twitch-auth-token.txt`: the `auth-token` cookie of a Twitch account.
//!
//! Nothing here prints a secret: results are `SIGNIN` lines naming the
//! check, its outcome and non-secret detail (video ids, the Twitch login).
//! YouTube needs `RENARD_BOTGUARD_BIN` (signed-in fetches go through
//! botguard, as in production).

use std::path::PathBuf;

use extractor::{Extractor, RustyPipeExtractor};
use model::credentials::Credentials;
use model::video_id::VideoId;

/// Age-restricted videos (signed-out viewers get a login wall); the first
/// one that is walled anonymously is the test subject.
const AGE_WALLED: [&str; 4] = ["HtVdAasjOgU", "6SJNVb0GnPI", "Tq92D6wQ1mg", "07FYdnEawAQ"];
/// An ordinary public video (the SABR control).
const ORDINARY_VIDEO: &str = "dQw4w9WgXcQ";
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
    std::env::var_os("RENARD_SIGNIN_DIR")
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
#[ignore = "network + a real YouTube account (RENARD_SIGNIN_DIR)"]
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
    let credentials = Credentials::from_cookie_header(header.clone()).expect("a cookie header");
    let bin = std::env::var_os("RENARD_BOTGUARD_BIN")
        .map(PathBuf::from)
        .expect("RENARD_BOTGUARD_BIN points at rustypipe-botguard");
    let storage = std::env::temp_dir().join(format!("renard-signin-{}", std::process::id()));
    std::fs::create_dir_all(&storage).expect("storage dir");

    youtube_session_check(&storage, &header).await;

    // The production default: anonymous fetches through MWEB; signed-in
    // retries use `signed_in_player_client` whatever this is.
    let config = extractor::BotguardConfig {
        bin,
        snapshot_file: storage.join("bg_snapshot.bin"),
    };
    let extractor =
        RustyPipeExtractor::with_botguard(&storage, config, extractor::SabrPlayerClient::Mweb)
            .expect("the botguard extractor starts");

    let mut walled = Vec::new();
    for id in AGE_WALLED {
        let video = VideoId::try_new(id).expect("a video id");
        match extractor.streams(&video).await {
            Err(error) if error.is_login_wall() => walled.push(video),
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
    if walled.is_empty() {
        report(
            "youtube_cookies",
            true,
            "skipped: no candidate video is login-walled right now",
        );
        return;
    }
    let mut unlocked = Vec::new();
    for video in &walled {
        match extractor
            .streams_with_credentials(video, &credentials)
            .await
        {
            Ok(streams) => {
                let formats = streams.video_streams.len() + streams.audio_streams.len();
                let direct = streams
                    .video_streams
                    .iter()
                    .chain(&streams.audio_streams)
                    .filter(|stream| stream.url.as_deref().is_some_and(|url| !url.is_empty()))
                    .count();
                report(
                    "youtube_signed_in_video",
                    formats > 0,
                    &format!(
                        "{}: {formats} formats, {direct} with a direct URL",
                        video.as_str()
                    ),
                );
                if formats > 0 {
                    unlocked.push((video.clone(), streams));
                }
            }
            Err(error) => report(
                "youtube_signed_in_video",
                false,
                &format!("{}: {error}", video.as_str()),
            ),
        }
    }
    report(
        "youtube_cookies",
        !unlocked.is_empty(),
        &format!(
            "{} of {} age-walled videos unlocked signed in",
            unlocked.len(),
            walled.len()
        ),
    );
    assert!(
        !unlocked.is_empty(),
        "no age-walled video unlocked signed in"
    );

    // Control: the same SABR fetch, anonymous, on an ordinary video
    // through the signed-in client. Tells "signed-in sessions are refused"
    // apart from "SABR is broken for everyone right now".
    let control_config = extractor::BotguardConfig {
        bin: std::env::var_os("RENARD_BOTGUARD_BIN")
            .map(PathBuf::from)
            .expect("botguard bin"),
        snapshot_file: storage.join("bg_snapshot_control.bin"),
    };
    let control = RustyPipeExtractor::with_botguard(
        &storage,
        control_config,
        extractor::signed_in_player_client(),
    )
    .expect("the control extractor starts");
    let ordinary = VideoId::try_new(ORDINARY_VIDEO).expect("a video id");
    match control.streams_fresh(&ordinary).await {
        Ok(streams) => {
            sabr_serves("youtube_anonymous_sabr", &ordinary, &streams).await;
        }
        Err(error) => report(
            "youtube_anonymous_sabr",
            false,
            &format!("{ORDINARY_VIDEO}: fetch failed: {error}"),
        ),
    }

    match extractor
        .streams_with_credentials(&ordinary, &credentials)
        .await
    {
        Ok(streams) => {
            sabr_serves("youtube_signed_in_ordinary_sabr", &ordinary, &streams).await;
        }
        Err(error) => report(
            "youtube_signed_in_ordinary_sabr",
            false,
            &format!("{ORDINARY_VIDEO}: fetch failed: {error}"),
        ),
    }

    // Report-only (2026-12-08): an age-restricted signed-in SABR session
    // gets protection status 2 (attestation pending) with either a
    // datasync- or a video-bound token, while the same account's session
    // on an ordinary video gets status 1. Open item in PLAN.md.
    let (video, streams) = &unlocked[0];
    sabr_serves("youtube_signed_in_sabr", video, streams).await;
}

/// Opens a SABR session from an answer fetched with the signed-in client,
/// exactly like `/x/dash` does, and fetches the first segment of the first
/// format. Reports only sizes, errors and protection-status values.
async fn sabr_serves(check: &str, video: &VideoId, streams: &model::Streams) -> bool {
    let client = extractor::signed_in_player_client();
    let Some(input) = api::sabr_input_from_streams(streams, client) else {
        report(
            check,
            false,
            &format!(
                "{}: the signed-in answer has no SABR inputs",
                video.as_str()
            ),
        );
        return false;
    };
    let mut transport = sabr::HttpSabrTransport::new().with_user_agent(
        extractor::sabr_client_identity(client)
            .user_agent
            .into_owned(),
    );
    if let Some(headers) = extractor::sabr_browser_headers(client) {
        transport = transport.with_browser_headers(headers);
    }
    let stream = match sabr::SabrStream::open(input, transport, sabr::StreamLimits::default()) {
        Ok(stream) => stream,
        Err(error) => {
            report(
                check,
                false,
                &format!("{}: open rejected: {error}", video.as_str()),
            );
            return false;
        }
    };
    let Some(key) = stream.formats().first().map(|format| format.key.clone()) else {
        report(
            check,
            false,
            &format!("{}: no format described", video.as_str()),
        );
        stream.close();
        return false;
    };
    let itag = key.itag;
    // Media segments are numbered from 1: segment 0 never arrives.
    let result = stream.get_segment(&sabr::FormatId::from(key), 1).await;
    let statuses = stream.protection_status_values();
    stream.close();
    match result {
        Ok(bytes) => {
            report(
                check,
                true,
                &format!(
                    "{}: itag {itag} segment 1 served ({} bytes)",
                    video.as_str(),
                    bytes.len()
                ),
            );
            true
        }
        Err(error) => {
            report(
                check,
                false,
                &format!(
                    "{}: itag {itag} segment 1 failed: {error}; token attached: {}; \
                     protection-status values {:?}",
                    video.as_str(),
                    streams.po_token.is_some(),
                    statuses
                ),
            );
            false
        }
    }
}

/// Whether YouTube sees a signed-in account at all, apart from the age
/// wall: resolving the session fails when YouTube sees no login.
async fn youtube_session_check(storage: &std::path::Path, header: &str) {
    let client = match rustypipe::client::RustyPipe::builder()
        .storage_dir(storage)
        .build()
    {
        Ok(client) => client,
        Err(error) => {
            report("youtube_session", false, &format!("client: {error}"));
            return;
        }
    };
    let cookie = match rustypipe::client::UserAuthCookie::new(header) {
        Ok(cookie) => cookie,
        Err(error) => {
            report("youtube_session", false, &format!("cookie: {error}"));
            return;
        }
    };
    match Box::pin(client.user_auth_resolve_cookie(&cookie)).await {
        Ok(_) => report(
            "youtube_session",
            true,
            "signed in (YouTube resolved the session)",
        ),
        Err(error) => report("youtube_session", false, &format!("not signed in: {error}")),
    }
}

#[tokio::test]
#[ignore = "network + a real Twitch account (RENARD_SIGNIN_DIR)"]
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

/// The collaboration-video uploader check of `extractor/tests/live_streams.rs`,
/// signed in (owner 12-27: guests are often bot-walled from the test
/// address): the signed-in page's answer names the collaborators too.
#[tokio::test]
#[ignore = "network + a real YouTube account (RENARD_SIGNIN_DIR)"]
async fn net_signin_collaboration_video_names_its_uploader() {
    let Some(raw) = secret("youtube-cookies.txt") else {
        report(
            "youtube_collaboration",
            true,
            "skipped: no youtube-cookies.txt",
        );
        return;
    };
    let now = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_secs(),
    )
    .expect("time fits");
    let header = api::normalize_cookie_input(&raw, now)
        .unwrap_or_else(|error| panic!("the cookie file was refused: {error}"));
    let credentials = Credentials::from_cookie_header(header).expect("a cookie header");
    let bin = std::env::var_os("RENARD_BOTGUARD_BIN")
        .map(PathBuf::from)
        .expect("RENARD_BOTGUARD_BIN points at rustypipe-botguard");
    let storage = std::env::temp_dir().join(format!("renard-signin-collab-{}", std::process::id()));
    std::fs::create_dir_all(&storage).expect("storage dir");
    let config = extractor::BotguardConfig {
        bin,
        snapshot_file: storage.join("bg_snapshot.bin"),
    };
    let extractor =
        RustyPipeExtractor::with_botguard(&storage, config, extractor::SabrPlayerClient::Mweb)
            .expect("the botguard extractor starts");
    let video_id = VideoId::try_new("l5OZu-IrXpw").expect("valid video ID");
    let streams = extractor
        .streams_with_credentials(&video_id, &credentials)
        .await
        .expect("a collaboration video loads signed in");
    std::fs::remove_dir_all(&storage).ok();
    let uploader = streams.uploader.unwrap_or_default();
    report("youtube_collaboration", true, &uploader);
    assert!(
        uploader.contains("Blender Studio"),
        "the collaborators are the uploader: {uploader}"
    );
    assert!(
        streams.uploader_avatar.is_some_and(|a| !a.is_empty()),
        "the first collaborator's avatar is the uploader avatar"
    );
    assert_eq!(
        streams.uploader_url.as_deref(),
        Some("/channel/UCz75RVbH8q2jdBJ4SnwuZZQ"),
        "the uploader links the first collaborator"
    );
}
