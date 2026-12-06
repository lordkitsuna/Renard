//! End-to-end clip resolution against YouTube (network access required).
//!
//! Run with `cargo test -p extractor -- --ignored`.

use std::path::Path;

use extractor::{ExtractError, Extractor, RustyPipeExtractor};

/// Upstream Piped's test clip ("A Boss Approaches", a 60 s clip).
const CLIP: &str = "Ugkx71jS31nwsms_Cc65oi7yXF1mILflhhrO";
/// The video it clips (navigation/resolve_url, 2026-12-06).
const CLIPPED_VIDEO: &str = "9bBRJM7ZaaU";

fn extractor() -> RustyPipeExtractor {
    RustyPipeExtractor::new(Path::new(".agent-tmp/rp-storage")).expect("rustypipe client builds")
}

#[tokio::test]
#[ignore = "requires network access"]
async fn net_clip_resolves_to_its_video() {
    let video = extractor()
        .resolve_clip(CLIP)
        .await
        .expect("the clip resolves");
    assert_eq!(video.as_str(), CLIPPED_VIDEO);
}

#[tokio::test]
#[ignore = "requires network access"]
async fn net_unknown_clip_is_not_found() {
    let result = extractor()
        .resolve_clip("UgkxThisClipDoesNotExist0000000000000")
        .await;
    assert!(
        matches!(result, Err(ExtractError::NotFound)),
        "an unknown clip is NotFound: {result:?}"
    );
}
