//! Search route tests.

mod common;

use axum::http::StatusCode;
use common::get_json;

#[tokio::test]
async fn search_requires_query_and_filter() {
    let (status, value) = get_json("/search").await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "missing q and filter are rejected with 400"
    );
    assert_eq!(
        value["message"], "query and filter are required parameters",
        "the message matches Piped"
    );
}

#[tokio::test]
async fn search_degrades_an_unknown_filter_to_all() {
    let (status, value) = get_json("/search?q=a&filter=nope").await;
    assert_eq!(
        status,
        StatusCode::OK,
        "an unknown filter no longer fails: it behaves like `all`"
    );
    assert_eq!(
        value["items"][0]["name"], "a stub search page",
        "the ordinary search runs, so the filter fell back to `all`"
    );
}

#[tokio::test]
async fn search_accepts_the_extra_piped_filter_names() {
    for filter in ["streams", "shorts", "films", "shows", "podcasts"] {
        let (status, value) = get_json(&format!("/search?q=x&filter={filter}")).await;
        assert_eq!(status, StatusCode::OK, "{filter} is accepted with 200");
        assert_eq!(
            value["items"][0]["name"], "a stub search page",
            "{filter} uses the ordinary search, not the music one"
        );
    }
}

#[tokio::test]
async fn suggestions_rejects_a_query_longer_than_100_chars() {
    let path = format!("/suggestions?query={}", "a".repeat(101));
    let (status, value) = get_json(&path).await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "a 101-char query is rejected with 400"
    );
    assert_eq!(
        value["message"], "query is too long",
        "the message matches Piped"
    );
}

#[tokio::test]
async fn nextpage_search_requires_nextpage() {
    let (status, value) = get_json("/nextpage/search?q=a").await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "missing nextpage is rejected with 400"
    );
    assert_eq!(
        value["message"], "query and nextpage are required parameter",
        "the message matches Piped"
    );
}

#[tokio::test]
async fn search_music_filters_reach_music_search_with_the_right_kind() {
    for filter in [
        "music_songs",
        "music_videos",
        "music_albums",
        "music_playlists",
        "music_artists",
    ] {
        let (status, value) = get_json(&format!("/search?q=x&filter={filter}")).await;
        assert_eq!(status, StatusCode::OK, "{filter} is accepted with 200");
        assert_eq!(
            value["items"][0]["name"],
            format!("music x {filter}"),
            "{filter} reaches music_search with its kind"
        );
    }
}

#[tokio::test]
async fn search_a_non_music_filter_still_uses_ordinary_search() {
    let (status, value) = get_json("/search?q=x&filter=videos").await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the ordinary search is used with 200"
    );
    assert_eq!(
        value["items"][0]["name"], "a stub search page",
        "the ordinary page is returned, so the music path was not used"
    );
}

#[tokio::test]
async fn nextpage_search_falls_back_to_the_music_nextpage() {
    let (status, value) = get_json("/nextpage/search?q=x&nextpage=music").await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the music token is accepted with 200"
    );
    assert_eq!(
        value["items"][0]["name"], "a stub music nextpage",
        "the music nextpage's page is returned"
    );
}

#[tokio::test]
async fn nextpage_search_rejects_a_token_neither_search_accepts() {
    let (status, value) = get_json("/nextpage/search?q=x&nextpage=dead").await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "a token rejected by both searches is rejected with 400"
    );
    assert_eq!(
        value["message"], "invalid nextpage",
        "the bad-nextpage message is kept"
    );
}

#[tokio::test]
async fn search_music_filter_gets_the_same_cache_control_as_ordinary_search() {
    let music = common::get("/search?q=x&filter=music_songs").await;
    let normal = common::get("/search?q=x&filter=videos").await;
    assert_eq!(
        music.status(),
        StatusCode::OK,
        "the music search returns 200"
    );
    let music_cache = common::cache_control(&music).expect("music /search sets cache-control");
    let normal_cache = common::cache_control(&normal).expect("/search sets cache-control");
    assert_eq!(
        music_cache, normal_cache,
        "music /search uses the ordinary /search cache-control"
    );
    assert_eq!(
        music_cache, "public, max-age=600",
        "the value matches the cache-control middleware mapping"
    );
}
