//! End-to-end comments tests against YouTube (network access required).
//!
//! Run with `cargo test -p extractor -- --ignored`.

use std::path::Path;

use extractor::Extractor;
use extractor::RustyPipeExtractor;
use model::video_id::VideoId;

/// Rick Astley — Never Gonna Give You Up.
const VIDEO: &str = "dQw4w9WgXcQ";

fn extractor() -> RustyPipeExtractor {
    RustyPipeExtractor::new(Path::new(".agent-tmp/rp-storage")).expect("rustypipe client builds")
}

fn video_id() -> VideoId {
    VideoId::try_new(VIDEO).expect("valid video ID")
}

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_comments_are_present_and_paged() {
    let page = extractor()
        .comments(&video_id())
        .await
        .expect("comments work");
    assert!(!page.comments.is_empty(), "video has comments");
    assert!(
        !page.comments[0].comment_id.is_empty(),
        "first comment has an id"
    );
    assert!(!page.disabled, "comments are not disabled for this video");
    assert!(
        page.nextpage.is_some(),
        "a popular video returns a next-page token"
    );
}

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_comments_next_differs_from_first() {
    let extractor = extractor();
    let id = video_id();
    let page = extractor.comments(&id).await.expect("comments work");
    let token = page.nextpage.expect("next-page token present");
    let next = extractor
        .comments_next(&id, &token)
        .await
        .expect("next page works");
    assert!(!next.comments.is_empty(), "next page returned comments");
    let first_id = &page.comments[0].comment_id;
    let next_id = &next.comments[0].comment_id;
    assert_ne!(
        first_id, next_id,
        "the next page does not repeat the first comment"
    );
}

#[tokio::test]
#[ignore = "requires network access to YouTube"]
async fn net_comment_with_replies_has_replies_page() {
    let extractor = extractor();
    let id = video_id();
    let page = extractor.comments(&id).await.expect("comments work");
    let with_replies = page
        .comments
        .iter()
        .find(|c| c.reply_count > 0)
        .expect("at least one comment has replies");
    let token = with_replies
        .replies_page
        .as_deref()
        .expect("a comment with replies has a replies page");
    let replies = extractor
        .comments_next(&id, token)
        .await
        .expect("replies page works");
    assert!(
        !replies.comments.is_empty(),
        "replies page returned comments"
    );
}
