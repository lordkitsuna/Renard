//! Relay route tests: `/sponsors`, `/dearrow` and `/trending`.

mod common;

use axum::http::StatusCode;
use common::{get_json, get_json_with_relay, relay_config, relay_server, serve};
use serde_json::json;
use tokio::net::TcpListener;

#[tokio::test]
async fn sponsors_returns_the_matching_segment() {
    let server = serve(relay_server()).await;
    let (status, value) = get_json_with_relay(
        "/sponsors/dQw4w9WgXcQ?category=%5B%22sponsor%22%5D",
        relay_config(&server),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "/sponsors returns 200");
    assert_eq!(
        value,
        json!({"videoID": "dQw4w9WgXcQ", "segment": [5.0, 9.0], "category": "sponsor"}),
        "the matching segment passes through untouched"
    );
}

#[tokio::test]
async fn sponsors_returns_an_empty_object_without_a_matching_segment() {
    let server = serve(relay_server()).await;
    let (status, value) = get_json_with_relay(
        "/sponsors/abcdefghijk?category=%5B%22sponsor%22%5D",
        relay_config(&server),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "/sponsors returns 200");
    assert_eq!(
        value,
        json!({}),
        "a video with no segment is an empty object"
    );
}

#[tokio::test]
async fn sponsors_requires_a_category() {
    let server = serve(relay_server()).await;
    let (status, value) = get_json_with_relay("/sponsors/dQw4w9WgXcQ", relay_config(&server)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a missing category is 400");
    assert_eq!(
        value["message"], "category is a required parameter",
        "the message matches the spec"
    );
}

#[tokio::test]
async fn sponsors_rejects_an_oversized_category_list() {
    let server = serve(relay_server()).await;
    let names: Vec<String> = (0..33).map(|n| format!("c{n}")).collect();
    let list = serde_json::to_string(&names).expect("a list serializes");
    let path = format!("/sponsors/dQw4w9WgXcQ?category={}", urlencode(&list));
    let (status, value) = get_json_with_relay(&path, relay_config(&server)).await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "33 categories exceed the limit"
    );
    assert_eq!(
        value["message"], "category is too long",
        "the message names the list"
    );
}

/// Percent-encodes the characters a JSON list puts in a query value.
fn urlencode(raw: &str) -> String {
    raw.replace('%', "%25")
        .replace('[', "%5B")
        .replace(']', "%5D")
        .replace('"', "%22")
        .replace(',', "%2C")
}

#[tokio::test]
async fn sponsors_rejects_an_invalid_video_id() {
    let server = serve(relay_server()).await;
    let (status, value) = get_json_with_relay(
        "/sponsors/notanid?category=%5B%22sponsor%22%5D",
        relay_config(&server),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "an invalid video ID is 400"
    );
    assert_eq!(
        value["message"], "invalid video ID",
        "the message matches the spec"
    );
}

#[tokio::test]
async fn sponsors_all_servers_down_is_a_502() {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("binds a local port");
    let address = listener.local_addr().expect("bound address");
    drop(listener);
    let (status, value) = get_json_with_relay(
        "/sponsors/dQw4w9WgXcQ?category=%5B%22sponsor%22%5D",
        relay_config(&format!("http://{address}")),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_GATEWAY, "all servers down is 502");
    assert_eq!(
        value["message"], "All SponsorBlock servers are down",
        "the message matches the spec"
    );
}

#[tokio::test]
async fn dearrow_returns_objects_keyed_by_video_id() {
    let server = serve(relay_server()).await;
    let (status, value) = get_json_with_relay(
        "/dearrow?videoIds=dQw4w9WgXcQ,abcdefghijk",
        relay_config(&server),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "/dearrow returns 200");
    assert_eq!(
        value["dQw4w9WgXcQ"]["titles"][0]["text"], "test",
        "the known id keeps its titles"
    );
    assert_eq!(
        value["dQw4w9WgXcQ"]["videoDuration"], 200.0,
        "the known id keeps its videoDuration"
    );
    assert_eq!(
        value["abcdefghijk"]["titles"],
        json!([]),
        "the unknown id gets the default object"
    );
    assert!(
        value["abcdefghijk"]["randomTime"].is_number(),
        "the default object carries a randomTime"
    );
}

#[tokio::test]
async fn dearrow_requires_video_ids() {
    let server = serve(relay_server()).await;
    let (status, value) = get_json_with_relay("/dearrow", relay_config(&server)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "missing videoIds is 400");
    assert_eq!(
        value["message"], "videoIds is a required parameter",
        "the message matches the spec"
    );
}

#[tokio::test]
async fn dearrow_rejects_too_many_video_ids() {
    let server = serve(relay_server()).await;
    let ids = (0..51)
        .map(|index| format!("{index:0>11}"))
        .collect::<Vec<_>>()
        .join(",");
    let (status, value) =
        get_json_with_relay(&format!("/dearrow?videoIds={ids}"), relay_config(&server)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "51 ids exceed the limit");
    assert_eq!(
        value["message"], "too many videoIds",
        "the message matches the spec"
    );
}

#[tokio::test]
async fn dearrow_rejects_an_invalid_video_id() {
    let server = serve(relay_server()).await;
    let (status, value) =
        get_json_with_relay("/dearrow?videoIds=notanid", relay_config(&server)).await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "an invalid video ID is 400"
    );
    assert_eq!(
        value["message"], "invalid video ID",
        "the message matches the spec"
    );
}

#[tokio::test]
async fn dearrow_proxies_non_original_thumbnails() {
    let server = serve(relay_server()).await;
    let (status, value) =
        get_json_with_relay("/dearrow?videoIds=dQw4w9WgXcQ", relay_config(&server)).await;
    assert_eq!(status, StatusCode::OK, "/dearrow returns 200");
    let thumbnails = value["dQw4w9WgXcQ"]["thumbnails"]
        .as_array()
        .expect("thumbnails is an array");
    assert_eq!(
        thumbnails[0]["thumbnail"],
        "http://127.0.0.1:8080/proxy/api/v1/getThumbnail?videoID=dQw4w9WgXcQ&time=5.0&host=dearrow-thumb.ajay.app",
        "the non-original thumbnail routes through the proxy"
    );
    assert_eq!(
        thumbnails[1]["thumbnail"], "orig.jpg",
        "the original thumbnail stays untouched"
    );
}

#[tokio::test]
async fn trending_returns_an_empty_list() {
    let (status, value) = get_json("/trending").await;
    assert_eq!(status, StatusCode::OK, "/trending returns 200");
    assert_eq!(value, json!([]), "the empty list stays for legacy clients");
}

#[tokio::test]
async fn trending_ignores_the_region_query() {
    let (status, value) = get_json("/trending?region=US").await;
    assert_eq!(
        status,
        StatusCode::OK,
        "/trending with a region returns 200"
    );
    assert_eq!(value, json!([]), "the region is ignored");
}
