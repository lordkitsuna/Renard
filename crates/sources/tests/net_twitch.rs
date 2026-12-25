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
        match source.playback(login).await {
            Ok(playback) => {
                live = Some((login, playback));
                break;
            }
            // Offline (or gone) is a reason to try the next candidate; any
            // other answer means the request itself is broken (12-20: a GQL
            // schema change hid behind "nobody is live").
            Err(SourceError::Unavailable { .. } | SourceError::NotFound) => {}
            Err(SourceError::Throttled) => {
                eprintln!("Twitch is throttling this address, skipping");
                return;
            }
            Err(other) => panic!("the playback request for {login} failed: {other}"),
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

/// lib-3: the display-data query's field names are the ones Twitch serves
/// (a wrong name fails the whole request) and the answer is filled in.
#[tokio::test]
#[ignore = "net_twitch_channel_meta: hits the public Twitch GraphQL endpoint"]
async fn net_twitch_channel_meta() {
    use sources::ChannelMetaSource;
    let source = TwitchSource::web();
    let channel = model::source::ChannelRef {
        service: model::source::Service::Twitch,
        id: "12826".to_owned(),
        login_or_handle: Some("twitch".to_owned()),
        name: None,
    };
    let unknown = model::source::ChannelRef {
        login_or_handle: Some("this-login-does-not-exist-9f3a".to_owned()),
        ..channel.clone()
    };
    let metas = source
        .channel_meta(&[channel, unknown])
        .await
        .expect("the display-data query is accepted");
    assert_eq!(metas.len(), 1, "unknown logins are left out: {metas:?}");
    let meta = &metas[0];
    assert_eq!(meta.channel_id, "12826");
    assert_eq!(meta.handle.as_deref(), Some("twitch"));
    assert!(meta.name.is_some(), "{meta:?}");
    assert!(
        meta.avatar_url
            .as_deref()
            .is_some_and(|url| url.starts_with("https://")),
        "{meta:?}"
    );
    assert!(meta.description.is_some(), "{meta:?}");
}

/// lib-5: `vod_info` answers a real saved broadcast with Twitch's sized
/// thumbnail template, and an unknown id is NotFound.
#[tokio::test]
#[ignore = "net_twitch_vod_info: hits the public Twitch GraphQL endpoint"]
async fn net_twitch_vod_info() {
    let source = TwitchSource::web();
    let mut checked = false;
    for login in ["shroud", "caedrel", "xqc", "kaicenat"] {
        let Ok(page) = source.list_vods(login, None).await else {
            continue;
        };
        // The newest VOD may still be recording; an older one is finished.
        let Some(vod) = page.items.get(1) else {
            continue;
        };
        let info = source
            .vod_info(&vod.id)
            .await
            .expect("a listed VOD resolves");
        assert_eq!(info.id, vod.id);
        assert!(
            info.length_seconds.is_some_and(|seconds| seconds > 0),
            "{info:?}"
        );
        assert!(info.created_at_ms.is_some(), "{info:?}");
        assert!(
            info.thumbnail
                .as_deref()
                .is_some_and(|url| url.contains("{width}x{height}")),
            "{info:?}"
        );
        checked = true;
        break;
    }
    assert!(checked, "no candidate channel had two saved broadcasts");
    match source.vod_info("1").await {
        Err(SourceError::NotFound) => {}
        other => panic!("an unknown VOD must be NotFound, got {other:?}"),
    }
}

/// twitch-search-1: a search without an integrity token still answers:
/// the official channel is among the channels for "twitch", and a popular
/// category's word finds live streams.
#[tokio::test]
#[ignore = "net_twitch_search_answers: hits the public Twitch GraphQL endpoint"]
async fn net_twitch_search_answers() {
    let source = TwitchSource::web();
    let found = source.search("twitch").await.expect("the search answers");
    assert!(
        found
            .channels
            .iter()
            .any(|channel| channel.login == "twitch"),
        "the official channel is found: {:?}",
        found.channels.iter().map(|c| &c.login).collect::<Vec<_>>()
    );
    let live = source
        .search("minecraft")
        .await
        .expect("the search answers");
    assert!(!live.streams.is_empty(), "someone streams Minecraft");
    assert!(live.streams.iter().all(|stream| !stream.login.is_empty()));
}
