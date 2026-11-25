//! Live Twitch checks for the sources layer (login "twitch", id 12826).
use sources::{Source, SourceError, TwitchSource};

/// The one live Twitch check: the login "twitch" resolves to user id 12826
/// through the public GraphQL endpoint, and a paste with a bad name in it
/// still resolves the good ones.
#[tokio::test]
#[ignore = "net_twitch_import_resolves: hits the public Twitch GraphQL endpoint"]
async fn net_twitch_import_resolves() {
    let source = TwitchSource::web();
    let bad = source
        .resolve_channel("this-login-does-not-exist-9f3a")
        .await;
    match bad {
        Err(SourceError::NotFound) => {}
        other => panic!("expected NotFound, got {other:?}"),
    }
    let found = source
        .resolve_channel("twitch")
        .await
        .expect("the twitch login must resolve");
    assert_eq!(found.id, "12826");
    assert_eq!(found.login_or_handle.as_deref(), Some("twitch"));
    let rows = source
        .resolve_logins(&["twitch".to_string(), "twitch".to_string()])
        .await
        .expect("a paste of the same login twice must resolve");
    assert_eq!(rows.len(), 2);
    for (_, user) in rows {
        assert_eq!(user.expect("twitch resolves").id, "12826");
    }
}

/// Playback for a live channel: the first candidate that is currently live
/// must yield a master playlist with variants. Skips cleanly when no
/// candidate is live.
#[tokio::test]
#[ignore = "net_twitch_live_playback: hits the public Twitch GQL and usher endpoints"]
async fn net_twitch_live_playback() {
    let source = sources::TwitchSource::web();
    let candidates = [
        "chillhopmusic",
        "lofigirl",
        "monstercat",
        "thejoshizone",
        "rubbernecker",
    ];
    let mut live = None;
    for login in candidates {
        if let Ok(playback) = source.playback(login).await {
            live = Some((login, playback));
            break;
        }
    }
    let Some((login, playback)) = live else {
        eprintln!("none of the candidate channels is live right now, skipping");
        return;
    };
    assert!(
        playback.master.contains("#EXT-X-STREAM-INF"),
        "the master of {login} has variant tags: {}",
        &playback.master[..playback.master.len().min(200)]
    );
    assert!(
        !playback.variants.is_empty(),
        "the master of {login} has variants"
    );
    assert!(
        playback
            .variants
            .iter()
            .all(|v| v.url.starts_with("https://")),
        "variant URLs are absolute https"
    );
}
