//! End-to-end test against the real SponsorBlock, DeArrow and RYD servers
//! (network access required).
//!
//! Run with `cargo test -p relay -- --ignored`.

use relay::DeArrowClient;
use relay::RelayConfig;
use relay::RydClient;
use relay::SponsorBlockClient;
use serde_json::Value;

fn categories() -> Vec<String> {
    [
        "sponsor",
        "intro",
        "outro",
        "selfpromo",
        "interaction",
        "music_offtopic",
    ]
    .iter()
    .map(ToString::to_string)
    .collect()
}

#[tokio::test]
#[ignore = "requires network access to the SponsorBlock servers"]
async fn live_sponsors_lookup() {
    let client = SponsorBlockClient::new(RelayConfig::default());

    let value = client
        .sponsors("dQw4w9WgXcQ", &categories(), None)
        .await
        .expect("sponsors lookup succeeds");

    assert!(
        value.is_object(),
        "the response is a JSON object (possibly empty), got {value}"
    );
}

#[tokio::test]
#[ignore = "requires network access to the DeArrow servers"]
async fn live_dearrow_lookup() {
    let client = DeArrowClient::new(RelayConfig::default());
    let video_ids = vec!["dQw4w9WgXcQ".to_string()];

    let result = client.dearrow(&video_ids, |url| url.to_string()).await;

    let entry = result
        .get("dQw4w9WgXcQ")
        .expect("the requested id is present");
    assert!(
        entry.is_object(),
        "the DeArrow entry is a JSON object, got {entry}"
    );
    assert!(
        entry.get("titles").is_some_and(Value::is_array),
        "titles is an array, got {entry}"
    );
    assert!(
        entry.get("thumbnails").is_some_and(Value::is_array),
        "thumbnails is an array, got {entry}"
    );
}

#[tokio::test]
#[ignore = "requires network access to the Return YouTube Dislike API"]
async fn live_ryd_rating() {
    let client = RydClient::new(RelayConfig::default());

    let rating = client
        .rating("dQw4w9WgXcQ")
        .await
        .expect("the RYD rating is present");

    assert!(
        rating > 1.0 && rating <= 5.0,
        "the RYD rating is in (1, 5], got {rating}"
    );
}
