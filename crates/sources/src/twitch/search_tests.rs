//! Twitch search (twitch-search-1) against the local GQL stub, with an
//! answer in the shape the live endpoint gave on 2026-12-25 (written by
//! hand, no capture).

use serde_json::json;

use crate::twitch::tests::Stub;

fn answer() -> String {
    json!({ "data": {
        "searchUsers": { "edges": [
            { "node": { "id": "1", "login": "lofigirl", "displayName": "LofiGirl",
                "profileImageURL": "https://static-cdn.jtvnw.net/a.png",
                "followers": { "totalCount": 12000 }, "stream": { "id": "9" } } },
            { "node": { "id": "2", "login": "quiet_one", "displayName": "",
                "profileImageURL": null, "followers": null, "stream": null } },
            { "node": { "id": "3", "login": "../bad", "displayName": "Bad" } },
            { "node": null }
        ] },
        "searchStreams": { "edges": [
            { "node": { "id": "9", "title": "beats to relax", "viewersCount": 5000,
                "createdAt": "2026-12-25T10:00:00Z",
                "previewImageURL": "https://static-cdn.jtvnw.net/p.jpg",
                "game": { "displayName": "Music" },
                "broadcaster": { "id": "1", "login": "lofigirl", "displayName": "LofiGirl" } } },
            { "node": { "id": "10", "title": "no broadcaster", "broadcaster": null } }
        ] }
    } })
    .to_string()
}

#[tokio::test]
async fn a_search_reads_channels_and_live_streams() {
    let stub = Stub::start().await;
    stub.push(200, &answer());
    let found = stub
        .source()
        .search("  lofi  ")
        .await
        .expect("the search answers");

    let logins: Vec<&str> = found.channels.iter().map(|c| c.login.as_str()).collect();
    assert_eq!(
        logins,
        vec!["lofigirl", "quiet_one"],
        "odd logins and null nodes are dropped"
    );
    let first = &found.channels[0];
    assert_eq!(first.name, "LofiGirl");
    assert_eq!(first.followers, Some(12_000));
    assert!(first.live);
    let second = &found.channels[1];
    assert_eq!(
        second.name, "quiet_one",
        "an empty display name falls back to the login"
    );
    assert!(!second.live);
    assert_eq!(second.avatar_url, None);

    assert_eq!(
        found.streams.len(),
        1,
        "a stream without a broadcaster is dropped"
    );
    let stream = &found.streams[0];
    assert_eq!(stream.login, "lofigirl");
    assert_eq!(stream.title, "beats to relax");
    assert_eq!(stream.viewers, Some(5_000));
    assert_eq!(stream.game.as_deref(), Some("Music"));
    assert!(stream.started_ms.is_some());

    let heads = stub.heads().join("\n");
    assert!(heads.contains("POST /gql"), "one GQL request: {heads}");
}

#[tokio::test]
async fn an_empty_query_asks_nothing() {
    let stub = Stub::start().await;
    let found = stub.source().search("   ").await.expect("nothing to ask");
    assert!(found.channels.is_empty() && found.streams.is_empty());
    assert!(stub.heads().is_empty(), "no request");
}

#[tokio::test]
async fn a_throttled_search_says_so() {
    let stub = Stub::start().await;
    stub.push(429, "{}");
    let error = stub.source().search("lofi").await.expect_err("throttled");
    assert!(matches!(error, crate::SourceError::Throttled), "{error:?}");
}
