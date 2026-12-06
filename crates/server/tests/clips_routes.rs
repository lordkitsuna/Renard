//! `GET /clips/{clipId}` (upstream `resolveClipId`): the clipped video's id,
//! cached `immutable`; unknown clips 404, malformed ids 400 before any
//! extractor call. No network: the stub extractor resolves one clip.

mod common;

use axum::http::{StatusCode, header};

use common::{STUB_CLIP, STUB_CLIPPED_VIDEO, cache_control, get, get_json};

#[tokio::test]
async fn a_clip_resolves_to_its_video_and_is_cached_for_good() {
    let response = get(&format!("/clips/{STUB_CLIP}")).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        cache_control(&response).as_deref(),
        Some("public, max-age=31536000, immutable")
    );
    assert_eq!(
        response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("application/json")
    );
    let (status, body) = get_json(&format!("/clips/{STUB_CLIP}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, serde_json::json!({ "videoId": STUB_CLIPPED_VIDEO }));
}

#[tokio::test]
async fn unknown_and_malformed_clips_are_refused() {
    let (status, _) = get_json("/clips/UgkxUnknownClip").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let response = get("/clips/UgkxUnknownClip").await;
    assert_eq!(cache_control(&response), None, "errors are not cached");
    let (status, _) = get_json("/clips/bad%20id").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}
