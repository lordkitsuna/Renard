//! The comment items and fragments of the watch page: the first-page section,
//! the "Load more" comments fragment, and the "Show replies" fragment, all on
//! the extractor's public `comments_next` core.

use axum::response::{Html, IntoResponse, Response};
use maud::{Markup, html};
use model::comments::{Comment, CommentsPage};

use crate::format::format_count;
use crate::urlenc::url_encode;

/// The load-more control of the comments section: a plain button the layout's
/// htmx swaps in place with the next fragment.
pub fn load_more_comments(id: &str, token: &str) -> Markup {
    let url = format!("/ui/watch/comments?v={id}&page={}", url_encode(token));
    html! {
        button hx-get=(url) hx-target="this" hx-swap="outerHTML" type="button" class="load-more" {
            "Load more"
        }
    }
}

/// The channel page of a comment author: the last non-empty path segment of
/// the author URL, else no link.
fn author_url(commentor_url: &str) -> Option<String> {
    let id = commentor_url
        .split('/')
        .rev()
        .find(|segment| !segment.is_empty())?;
    Some(format!("/ui/channel/{id}"))
}

/// One comment: the author (linked when known) with the pinned, creator-heart
/// and verified marks, the publish text, the text (the extractor's comment
/// HTML rebuilt by [`crate::rich_text`]: breaks, links, seekable timestamps),
/// the like count, the reply count and — only when a replies token exists — a
/// "Show replies" button loading into the comment's own replies container.
pub fn comment_item(comment: &Comment, video_id: &str) -> Markup {
    let button: Option<Markup> = comment.replies_page.as_deref().map(|token| {
        let url = format!("/ui/watch/replies?v={video_id}&page={}", url_encode(token));
        let target = format!("#replies-{}", comment.comment_id);
        html! {
            button
                hx-get=(url)
                hx-target=(target)
                hx-swap="innerHTML"
                type="button"
                class="show-replies"
            {
                (format!("Show replies ({})", comment.reply_count))
            }
        }
    });
    let container_id = format!("replies-{}", comment.comment_id);
    // YouTube sends an empty name for some channels without a handle.
    let name = if comment.author.trim().is_empty() {
        "Unnamed channel"
    } else {
        comment.author.as_str()
    };
    let author: Markup = match author_url(&comment.commentor_url) {
        Some(href) => html! {
            a href=(href) { (name) }
        },
        None => html! {
            (name)
        },
    };
    html! {
        div class="comment" {
            div class="comment-header" {
                (author)
                @if comment.verified {
                    span class="card-verified" title="Verified" { "✔" }
                }
                @if comment.pinned {
                    span class="comment-mark" title="Pinned" { "📌" }
                }
                @if comment.hearted {
                    span class="comment-mark" title="Creator's heart" { "❤" }
                }
                span class="comment-time" { (comment.commented_time.clone()) }
            }
            @if let Some(text) = &comment.comment_text {
                div class="comment-text" { (crate::rich_text::rich_markup(text, video_id, None)) }
            }
            div class="comment-meta" {
                @if comment.like_count >= 0 {
                    span {
                        (format_count(comment.like_count as u64)) " likes"
                    }
                }
                @if comment.reply_count > 0 {
                    span { (comment.reply_count) " replies" }
                }
            }
            @if let Some(button) = button {
                (button)
            }
            div id=(container_id) class="comment-replies" { }
        }
    }
}

/// The comments section of the watch page: the comment items of the first
/// page and the load-more control when a further page exists, or the
/// placeholder text when comments are disabled for the video.
pub fn comments_section(id: &str, page: &CommentsPage) -> Markup {
    let inner: Markup = if page.disabled {
        html! {
            p class="search-hint" { "Comments are turned off." }
        }
    } else {
        let comments: Vec<Markup> = page
            .comments
            .iter()
            .map(|comment| comment_item(comment, id))
            .collect();
        html! {
            div class="comment-list" {
                @for comment in comments { (comment) }
            }
            @if let Some(token) = &page.nextpage {
                (load_more_comments(id, token))
            }
        }
    };
    html! {
        section class="comments" {
            h2 { "Comments" }
            (inner)
        }
    }
}

/// The comments section of a video whose comments the extractor cannot
/// answer: a placeholder inside the section, with the page staying 200.
pub fn comments_section_unavailable() -> Markup {
    let inner = html! {
        p class="search-hint" { "Comments are unavailable." }
    };
    html! {
        section class="comments" {
            h2 { "Comments" }
            (inner)
        }
    }
}

/// The body of the "Load more" fragment: the comment items of one page and,
/// when a further page exists, the next load-more control.
pub fn comments_fragment_body(id: &str, page: &CommentsPage) -> Markup {
    let comments: Vec<Markup> = page
        .comments
        .iter()
        .map(|comment| comment_item(comment, id))
        .collect();
    html! {
        div class="comment-list" {
            @for comment in comments { (comment) }
        }
        @if let Some(token) = &page.nextpage {
            (load_more_comments(id, token))
        }
    }
}

/// The body of the "Show replies" fragment: the reply items of one page,
/// swapped into the parent comment's replies container.
pub fn replies_fragment_body(id: &str, page: &CommentsPage) -> Markup {
    let comments: Vec<Markup> = page
        .comments
        .iter()
        .map(|comment| comment_item(comment, id))
        .collect();
    html! {
        div class="comment-list" {
            @for comment in comments { (comment) }
        }
    }
}

/// The fragment view of a comment error: an error box htmx can swap in.
pub fn fragment_error() -> Response {
    Html(
        html! {
            div class="error" { "Comments are temporarily unavailable. Please try again in a minute." }
        }
        .into_string(),
    )
    .into_response()
}
