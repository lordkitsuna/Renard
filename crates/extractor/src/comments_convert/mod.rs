//! Converts rustypipe comment data into Piped comments JSON.

use model::comments::{Comment, CommentsPage};
use rustypipe::model::Comment as RustyComment;
use rustypipe::model::paginator::Paginator;
use rustypipe::model::richtext::ToHtml;

use crate::convert::best_thumbnail;
use crate::search_convert::encode_next;

/// Converts a comments paginator into a Piped [`CommentsPage`].
///
/// `comment_count` is the total comment count from the paginator (or `-1`
/// when unknown); the next-page token is derived from the paginator.
pub fn comments_from(paginator: &Paginator<RustyComment>, comment_count: i64) -> CommentsPage {
    CommentsPage {
        comments: paginator.items.iter().map(comment_from).collect(),
        nextpage: encode_next(paginator, None, None),
        disabled: false,
        comment_count,
    }
}

/// Converts a single rustypipe [`RustyComment`] into a Piped [`Comment`].
fn comment_from(comment: &RustyComment) -> Comment {
    let author = comment.author.as_ref();
    let html = comment.text.to_html();
    Comment {
        author: author.map(|a| a.name.clone()).unwrap_or_default(),
        thumbnail: author
            .and_then(|a| best_thumbnail(&a.avatar))
            .unwrap_or_default(),
        comment_id: comment.id.clone(),
        comment_text: if html.is_empty() { None } else { Some(html) },
        commented_time: comment.publish_date_txt.clone(),
        commentor_url: author
            .map(|a| format!("/channel/{}", a.id))
            .unwrap_or_default(),
        replies_page: encode_next(&comment.replies, None, None),
        like_count: comment.like_count.unwrap_or(0) as i64,
        reply_count: comment.reply_count as i64,
        hearted: comment.hearted,
        pinned: comment.pinned,
        verified: author.map(|a| a.verification.verified()).unwrap_or(false),
        creator_replied: false,
        channel_owner: comment.by_owner,
    }
}

#[cfg(test)]
mod tests;
