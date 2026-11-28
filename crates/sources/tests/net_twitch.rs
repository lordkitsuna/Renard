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

/// Chat replay of a VOD: one page from a known archived VOD, ascending
/// offsets, and a follow-up page through the returned cursor. Skips
/// cleanly when the reference VOD has been deleted or Twitch errors.
#[tokio::test]
#[ignore = "net_twitch_vod_chat_pages: hits the public Twitch GraphQL endpoint"]
async fn net_twitch_vod_chat_pages() {
    let source = TwitchSource::web();
    let page = match source.vod_chat("2943128086", 0).await {
        Ok(page) => page,
        Err(SourceError::NotFound) => {
            eprintln!("the reference VOD is gone, skipping");
            return;
        }
        Err(SourceError::Unavailable { reason }) => {
            eprintln!("the reference VOD is unavailable ({reason}), skipping");
            return;
        }
        Err(other) => panic!("unexpected error: {other:?}"),
    };
    let mut last = -1;
    let mut with_text = 0;
    for comment in &page.comments {
        assert!(
            comment.offset_seconds >= last,
            "offsets ascend: {} after {last}",
            comment.offset_seconds
        );
        last = comment.offset_seconds;
        if !comment.message.text.is_empty() {
            with_text += 1;
        }
    }
    assert!(
        page.comments.is_empty() || with_text > 0,
        "a non-empty page carries at least one message with text"
    );
    let Some(cursor) = page.next_cursor.clone() else {
        assert!(
            page.comments.is_empty(),
            "only an empty page may lack a cursor"
        );
        eprintln!("the reference VOD has no chat, skipping the second page");
        return;
    };
    let next = source
        .vod_chat_cursor("2943128086", Some(&cursor))
        .await
        .expect("the cursor continues the replay");
    assert!(
        !next.comments.is_empty(),
        "a page fetched by cursor has comments"
    );
}
