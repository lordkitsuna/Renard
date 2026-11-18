//! Piped-compatible comments JSON types.
//!
//! Mirrors the field names and JSON casing of Piped-Backend's comments
//! response (`GET /comments/{videoId}` and its nextpage response) so the
//! frontend receives the same shape as from a Piped instance.

use serde::{Deserialize, Serialize};

/// A single comment on a video (Piped `Comment`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors the five boolean fields of Piped's Comment JSON"
)]
pub struct Comment {
    /// Name of the channel that posted the comment.
    pub author: String,
    /// Avatar URL of the comment's author.
    pub thumbnail: String,
    /// YouTube id of the comment.
    pub comment_id: String,
    /// Comment text as HTML; `None` for text-less comments.
    pub comment_text: Option<String>,
    /// Relative time the comment was posted (e.g. "2 hours ago").
    pub commented_time: String,
    /// URL of the author's channel (e.g. "/channel/UC...").
    pub commentor_url: String,
    /// Token for fetching the comment's replies, `None` when it has none.
    pub replies_page: Option<String>,
    /// Number of likes the comment has.
    pub like_count: i64,
    /// Number of replies the comment has.
    pub reply_count: i64,
    /// Whether the current user hearted the comment (always false without auth).
    pub hearted: bool,
    /// Whether the comment is pinned by the video's creator.
    pub pinned: bool,
    /// Whether the author is a verified channel.
    pub verified: bool,
    /// Whether the video's creator replied to the comment.
    pub creator_replied: bool,
    /// Whether the author is the video's creator.
    pub channel_owner: bool,
}

/// A page of comments on a video (Piped `CommentsPage`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CommentsPage {
    /// Comments on this page.
    #[serde(default, deserialize_with = "crate::serde_support::null_as_default")]
    pub comments: Vec<Comment>,
    /// Token for the next page of comments, `None` when there is no more.
    pub nextpage: Option<String>,
    /// Whether comments are disabled for the video.
    pub disabled: bool,
    /// Total number of comments on the video; -1 when unknown.
    pub comment_count: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A full `Comment` and `CommentsPage` serialize with exactly the JSON
    /// keys LibreTube reads, with no extras.
    #[test]
    fn comment_and_page_use_the_liberetube_key_set() {
        let comment = Comment {
            author: "author".to_owned(),
            thumbnail: "thumbnail".to_owned(),
            comment_id: "commentId".to_owned(),
            comment_text: Some("commentText".to_owned()),
            commented_time: "commentedTime".to_owned(),
            commentor_url: "commentorUrl".to_owned(),
            replies_page: Some("repliesPage".to_owned()),
            like_count: 1,
            reply_count: 2,
            hearted: true,
            pinned: true,
            verified: true,
            creator_replied: true,
            channel_owner: true,
        };
        let value: serde_json::Value = serde_json::to_value(&comment).unwrap();
        let mut keys: Vec<&str> = value
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "author",
                "channelOwner",
                "commentId",
                "commentText",
                "commentedTime",
                "commentorUrl",
                "creatorReplied",
                "hearted",
                "likeCount",
                "pinned",
                "repliesPage",
                "replyCount",
                "thumbnail",
                "verified",
            ],
        );
        let page = CommentsPage {
            comments: vec![comment],
            nextpage: Some("nextpage".to_owned()),
            disabled: true,
            comment_count: 3,
        };
        let value: serde_json::Value = serde_json::to_value(&page).unwrap();
        let mut keys: Vec<&str> = value
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, ["commentCount", "comments", "disabled", "nextpage"]);
    }
}
