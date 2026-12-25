//! lib-1: playback failures carry a machine-readable `reason`; the
//! media-server routes (`/x/hls`, `/x/streams`) answer it with a precise
//! status, while the Piped `/streams` and the web player's `/x/dash` keep
//! their historic statuses.

mod common;

use axum::http::StatusCode;
use common::{AGE_WALLED_VIDEO, BOT_WALLED_VIDEO, MEMBERS_ONLY_VIDEO, get_json};

#[tokio::test]
async fn x_playlists_answer_the_reason_with_its_status() {
    for (video, status, reason) in [
        (AGE_WALLED_VIDEO, StatusCode::FORBIDDEN, "age_restricted"),
        (MEMBERS_ONLY_VIDEO, StatusCode::FORBIDDEN, "members_only"),
        ("goneVideo01", StatusCode::NOT_FOUND, "removed"),
        // ops-1: a bot check is the address, not the video: 503 (it
        // passes with time) and its own reason (was 500 "unavailable").
        (
            BOT_WALLED_VIDEO,
            StatusCode::SERVICE_UNAVAILABLE,
            "bot_check",
        ),
    ] {
        for path in [
            format!("/x/hls/{video}.m3u8"),
            format!("/x/hls/{video}/22.m3u8"),
        ] {
            let (got, body) = get_json(&path).await;
            assert_eq!(got, status, "{path}: {body}");
            assert_eq!(body["reason"], reason, "{path}: {body}");
            assert!(body["message"].is_string(), "{path}: {body}");
        }
    }
}

#[tokio::test]
async fn piped_streams_keeps_its_status_and_gains_the_reason() {
    let (status, body) = get_json(&format!("/x/dash/{AGE_WALLED_VIDEO}.mpd")).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
    assert_eq!(body["reason"], "age_restricted", "the web player's route");
    let (status, body) = get_json(&format!("/streams/{AGE_WALLED_VIDEO}")).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
    assert_eq!(body["reason"], "age_restricted");
    assert_eq!(body["error"], "unavailable", "the kind is unchanged");
    let (status, body) = get_json(&format!("/streams/{MEMBERS_ONLY_VIDEO}")).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
    assert_eq!(body["reason"], "members_only");
}

#[tokio::test]
async fn errors_without_a_video_reason_have_no_reason_field() {
    let (status, body) = get_json("/x/hls/short.m3u8").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(body.get("reason").is_none(), "{body}");
}
