use super::*;

fn author() -> serde_json::Value {
    serde_json::json!({
        "id": "UCauthor",
        "name": "Author Name",
        "avatar": [
            { "url": "https://example.com/av-small.jpg", "width": 80, "height": 80 },
            { "url": "https://example.com/av-large.jpg", "width": 480, "height": 480 }
        ],
        "verification": "verified",
        "subscriber_count": null
    })
}

fn fixture_page(
    author: Option<serde_json::Value>,
    replies_ctoken: Option<&str>,
) -> Paginator<RustyComment> {
    serde_json::from_value(serde_json::json!({
        "count": 500,
        "items": [
            {
                "id": "comment1",
                "text": [ { "Text": { "text": "Hello world" } } ],
                "author": author,
                "publish_date": "2026-10-01T00:00:00Z",
                "publish_date_txt": "2 hours ago",
                "like_count": 5,
                "reply_count": 2,
                "replies": {
                    "count": 2,
                    "items": [],
                    "ctoken": replies_ctoken,
                    "visitor_data": null,
                    "endpoint": "browse",
                    "authenticated": false
                },
                "by_owner": true,
                "pinned": true,
                "hearted": false
            }
        ],
        "ctoken": "comments-ctoken",
        "visitor_data": null,
        "endpoint": "browse",
        "authenticated": false
    }))
    .expect("valid comments JSON")
}

#[test]
fn converts_comment_fields() {
    let page = comments_from(&fixture_page(Some(author()), Some("replies-ctoken")), 500);
    assert_eq!(page.comments.len(), 1, "one comment converted");
    let comment = &page.comments[0];
    assert_eq!(comment.author, "Author Name");
    assert_eq!(
        comment.thumbnail, "https://example.com/av-large.jpg",
        "the largest avatar wins"
    );
    assert_eq!(comment.comment_id, "comment1");
    assert!(
        comment
            .comment_text
            .as_deref()
            .is_some_and(|text| text.contains("Hello world")),
        "comment text converted to html"
    );
    assert_eq!(comment.commented_time, "2 hours ago");
    assert_eq!(comment.commentor_url, "/channel/UCauthor");
    assert_eq!(comment.like_count, 5);
    assert_eq!(comment.reply_count, 2);
    assert!(!comment.hearted);
    assert!(comment.pinned);
    assert!(comment.verified, "author is verified");
    assert!(comment.channel_owner, "by_owner maps to channel_owner");
    assert!(!comment.creator_replied, "always false without auth");
    assert_eq!(page.comment_count, 500);
    assert!(!page.disabled);
    assert!(
        page.nextpage.is_some(),
        "next page encoded when a ctoken is present"
    );
}

#[test]
fn nextpage_encodes_the_comments_ctoken() {
    let page = comments_from(&fixture_page(Some(author()), Some("replies-ctoken")), 500);
    let nextpage = page.nextpage.expect("next page present");
    let decoded = crate::search_convert::decode_next(&nextpage).expect("token round-trips");
    assert_eq!(decoded.ctoken, "comments-ctoken");
}

#[test]
fn replies_ctoken_becomes_replies_page() {
    let page = comments_from(&fixture_page(Some(author()), Some("replies-ctoken")), 500);
    let comment = &page.comments[0];
    let replies = comment.replies_page.clone().expect("replies page present");
    let decoded = crate::search_convert::decode_next(&replies).expect("token round-trips");
    assert_eq!(decoded.ctoken, "replies-ctoken");
}

#[test]
fn no_replies_ctoken_means_no_replies_page() {
    let page = comments_from(&fixture_page(Some(author()), None), 500);
    assert_eq!(
        page.comments[0].replies_page, None,
        "a comment without a replies ctoken has no replies page"
    );
}

#[test]
fn comment_without_author_maps_to_defaults() {
    let page = comments_from(&fixture_page(None, Some("replies-ctoken")), 500);
    let comment = &page.comments[0];
    assert_eq!(comment.author, "");
    assert_eq!(comment.thumbnail, "");
    assert_eq!(comment.commentor_url, "");
    assert!(!comment.verified, "missing author is not verified");
}

#[test]
fn empty_comment_text_is_none() {
    let page = comments_from(
        &serde_json::from_value(serde_json::json!({
            "count": 1,
            "items": [
                {
                    "id": "comment1",
                    "text": [],
                    "author": null,
                    "publish_date": "2026-10-01T00:00:00Z",
                    "publish_date_txt": "2 hours ago",
                    "like_count": 0,
                    "reply_count": 0,
                    "replies": { "count": 0, "items": [], "ctoken": null, "endpoint": "browse" },
                    "by_owner": false,
                    "pinned": false,
                    "hearted": false
                }
            ],
            "ctoken": null,
            "visitor_data": null,
            "endpoint": "browse",
            "authenticated": false
        }))
        .expect("valid empty-text JSON"),
        1,
    );
    assert_eq!(
        page.comments[0].comment_text, None,
        "an empty comment has no text"
    );
}
