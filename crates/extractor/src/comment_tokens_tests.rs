use super::*;

#[tokio::test]
async fn a_remembered_token_is_returned_for_its_video() {
    let tokens = CommentTokens::default();
    tokens
        .remember("dQw4w9WgXcQ", Some("ctoken-1"), Some("visitor-1"))
        .await;
    assert_eq!(
        tokens.get("dQw4w9WgXcQ").await,
        Some(CommentToken {
            ctoken: "ctoken-1".to_owned(),
            visitor_data: Some("visitor-1".to_owned()),
        }),
        "the token and its visitor come back"
    );
    assert_eq!(
        tokens.get("jNQXAC9IVRw").await,
        None,
        "another video has none"
    );
}

#[tokio::test]
async fn a_missing_or_empty_token_is_not_kept() {
    let tokens = CommentTokens::default();
    tokens.remember("dQw4w9WgXcQ", None, Some("visitor")).await;
    tokens.remember("jNQXAC9IVRw", Some(""), None).await;
    assert_eq!(tokens.get("dQw4w9WgXcQ").await, None, "no token, no entry");
    assert_eq!(tokens.get("jNQXAC9IVRw").await, None, "empty, no entry");
}

#[tokio::test]
async fn a_token_expires_after_its_ttl() {
    let tokens = CommentTokens::new(10, Duration::from_millis(50));
    tokens.remember("dQw4w9WgXcQ", Some("ctoken"), None).await;
    assert!(
        tokens.get("dQw4w9WgXcQ").await.is_some(),
        "kept within the ttl"
    );
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert_eq!(tokens.get("dQw4w9WgXcQ").await, None, "gone after the ttl");
}

#[tokio::test]
async fn the_cache_is_bounded() {
    let tokens = CommentTokens::new(2, TOKEN_TTL);
    for index in 0..50 {
        tokens
            .remember(&format!("video-{index}"), Some("ctoken"), None)
            .await;
    }
    tokens.cache.run_pending_tasks().await;
    assert!(
        tokens.cache.entry_count() <= 2,
        "at most the capacity is kept: {}",
        tokens.cache.entry_count()
    );
}
