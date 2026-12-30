//! VOD chat replay: fetching the comments of a saved broadcast as it
//! happened, anchored at a playback offset.
//!
//! The source is the web player's persisted `VideoCommentsByOffsetOrCursor`
//! query (see [`gql::VOD_COMMENTS_PERSISTED_HASH`]), which works with the
//! public web Client-ID like every other GQL call here. The endpoint's own
//! edge cursor is rejected with `IntegrityCheckFailed` from non-browser
//! clients (probed 2026-11-28, exactly like the VOD list cursor), while
//! `contentOffsetSeconds` pages fine — so our opaque cursor is an offset
//! ("`o<seconds>`", same shape as [`crate::twitch::vod`]) and every page is
//! an offset request. A page is anchored *near* the requested offset and may
//! include comments before it (observed: hundreds of seconds of overlap), so
//! callers must de-duplicate by message id and ignore comments they have
//! already seen; the cursor we hand out is `max(offsetSeconds)+1` of the
//! page, clamped to advance.

use serde::Serialize;

use crate::error::SourceError;
use crate::twitch::TwitchSource;
use crate::twitch::gql::{
    GqlCommentBadge, GqlResponse, GqlVideoComment, GqlVideoCommentFragment,
    VOD_COMMENTS_PERSISTED_HASH, persisted_extensions,
};
use crate::twitch::vod::{format_cursor, parse_cursor};

/// `limit` we ask the endpoint for. Advisory: the endpoint answers with its
/// own window (up to ~60 comments) regardless.
const REQUEST_LIMIT: i64 = 100;

/// Hard cap on comments kept from one page, whatever the endpoint returns.
const MAX_PAGE_COMMENTS: usize = 100;

/// How far to advance the anchor when a page comes back empty although the
/// connection claims more (a comment-less stretch): enough to cross any gap
/// in a few hops, small enough to never skip a dense region's start.
const EMPTY_PAGE_JUMP_SECONDS: i64 = 600;

/// One replay comment: the chat message plus its position in the VOD.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VodChatComment {
    /// The message, in the same shape live chat uses (badges are passed
    /// through as GQL reports them; `tsMs` is 0 — replay clients place
    /// messages by `offsetSeconds`, not wall-clock).
    #[serde(flatten)]
    pub message: model::chat::ChatMessage,
    /// Seconds into the VOD where the comment was posted.
    pub offset_seconds: i64,
}

/// One page of [`TwitchSource::vod_chat`].
#[derive(Debug, Clone)]
pub struct VodChatPage {
    /// The page's comments in ascending `offsetSeconds` order (may start
    /// before the requested offset — see the module docs).
    pub comments: Vec<VodChatComment>,
    /// Opaque cursor for the next page; `None` at the end of the VOD's
    /// chat.
    pub next_cursor: Option<String>,
}

impl TwitchSource {
    /// Chat comments of the VOD `vod_id` in a window anchored at
    /// `offset_seconds`, ascending, with a cursor for the following window.
    /// Unknown or deleted VODs give [`SourceError::NotFound`]; a VOD whose
    /// chat no longer pages (offset past the end) gives an empty page
    /// without a cursor; 429 gives [`SourceError::Throttled`].
    pub async fn vod_chat(
        &self,
        vod_id: &str,
        offset_seconds: i64,
    ) -> Result<VodChatPage, SourceError> {
        if vod_id.is_empty() || !vod_id.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(SourceError::NotFound);
        }
        let offset = offset_seconds.max(0);
        let parsed = self
            .gql(
                "VideoCommentsByOffsetOrCursor",
                serde_json::json!({
                    "videoID": vod_id,
                    "contentOffsetSeconds": offset,
                    "limit": REQUEST_LIMIT
                }),
                None,
                Some(persisted_extensions(VOD_COMMENTS_PERSISTED_HASH)),
            )
            .await?;
        Ok(vod_chat_page(parsed, offset))
    }

    /// The cursor form of [`Self::vod_chat`]: same window semantics, with
    /// our opaque `o<seconds>` cursor decoded back into an offset.
    pub async fn vod_chat_cursor(
        &self,
        vod_id: &str,
        cursor: Option<&str>,
    ) -> Result<VodChatPage, SourceError> {
        let offset = match parse_cursor(cursor) {
            Some(offset) => offset,
            None => return Err(SourceError::Other("bad twitch vod chat cursor".to_owned())),
        };
        self.vod_chat(vod_id, offset).await
    }
}

/// Turns a GQL comments response into a page. `anchor` is the offset the
/// request used; the next cursor is built from the page's maximum offset
/// but clamped to advance past the anchor, so paging never loops even when
/// the endpoint keeps answering with a window that ends before the anchor.
fn vod_chat_page(parsed: GqlResponse, anchor: i64) -> VodChatPage {
    let Some(video) = parsed.data.and_then(|data| data.video) else {
        return VodChatPage {
            comments: Vec::new(),
            next_cursor: None,
        };
    };
    // `comments: null` means there is nothing at or after the anchor
    // (offset past the chat's end); a present connection with no edges is
    // just an empty window, which may still have a next page.
    let Some(connection) = video.comments else {
        return VodChatPage {
            comments: Vec::new(),
            next_cursor: None,
        };
    };
    let mut comments: Vec<VodChatComment> = Vec::new();
    let mut max_offset = anchor;
    for edge in connection.edges {
        let Some(node) = edge.node else { continue };
        if comments.len() >= MAX_PAGE_COMMENTS {
            break;
        }
        match vod_chat_comment(node) {
            Some(comment) => {
                max_offset = max_offset.max(comment.offset_seconds);
                comments.push(comment);
            }
            None => continue,
        }
    }
    let has_more = connection
        .page_info
        .as_ref()
        .is_some_and(|info| info.has_next_page);
    let next_cursor = if has_more {
        // Saturating: the offsets come from the answer and may be anything.
        let next = if comments.is_empty() {
            anchor.saturating_add(EMPTY_PAGE_JUMP_SECONDS)
        } else {
            max_offset.saturating_add(1)
        };
        Some(format_cursor(next.max(anchor.saturating_add(1))))
    } else {
        None
    };
    VodChatPage {
        comments,
        next_cursor,
    }
}

/// Converts one comment node. `None` only for nodes without a usable id
/// (nothing could de-duplicate them); every other field degrades to an
/// empty default so odd JSON never loses the message.
fn vod_chat_comment(node: GqlVideoComment) -> Option<VodChatComment> {
    let id = node.id.filter(|id| !id.is_empty())?;
    let message = node.message.unwrap_or_default();
    let (text, emotes) = comment_text(&message.fragments);
    let user_id = node
        .commenter
        .as_ref()
        .map(|user| user.id.clone())
        .unwrap_or_default();
    let login = node
        .commenter
        .as_ref()
        .and_then(|user| user.login.clone())
        .unwrap_or_default();
    let display_name = node
        .commenter
        .and_then(|user| user.display_name)
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| login.clone());
    Some(VodChatComment {
        message: model::chat::ChatMessage {
            id,
            ts_ms: 0,
            user_id,
            login,
            display_name,
            color: message.user_color,
            badges: message
                .user_badges
                .iter()
                .filter_map(comment_badge)
                .collect(),
            text,
            emotes,
            reply_to: None,
            is_action: false,
        },
        offset_seconds: node.content_offset_seconds.unwrap_or(0).max(0),
    })
}

/// A badge entry, skipping ones without a set name (unrenderable).
fn comment_badge(badge: &GqlCommentBadge) -> Option<model::chat::ChatBadge> {
    let name = badge.set_id.clone().filter(|name| !name.is_empty())?;
    Some(model::chat::ChatBadge {
        name,
        version: badge.version.clone().unwrap_or_else(|| "1".to_owned()),
    })
}

/// Joins the fragments into the message text and derives the inclusive
/// code-point ranges of the emotes: each fragment contributes its token
/// text, and an emote covers exactly its own token.
fn comment_text(fragments: &[GqlVideoCommentFragment]) -> (String, Vec<model::chat::ChatEmote>) {
    let mut text = String::new();
    let mut emotes: Vec<model::chat::ChatEmote> = Vec::new();
    for fragment in fragments {
        let piece = match &fragment.emote {
            // Some response shapes omit `token` and keep the token text in
            // the fragment's own `text`.
            Some(emote) => emote
                .token
                .clone()
                .filter(|token| !token.is_empty())
                .or_else(|| fragment.text.clone())
                .unwrap_or_default(),
            None => fragment.text.clone().unwrap_or_default(),
        };
        if let Some(emote) = &fragment.emote
            && let Some(id) = emote
                .emote_id
                .clone()
                .filter(|id| !id.is_empty())
                .or_else(|| emote.id.clone().filter(|id| !id.is_empty()))
        {
            let start: u32 = text.chars().count().try_into().unwrap_or(u32::MAX);
            let end: u32 = start
                .saturating_add(piece.chars().count() as u32)
                .saturating_sub(1);
            if !piece.is_empty() {
                emotes.push(model::chat::ChatEmote {
                    id,
                    start,
                    end,
                    url: None,
                });
            }
        }
        text.push_str(&piece);
    }
    (text, emotes)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::tests::Stub;
    use super::*;

    /// A realistic two-comment page: badges, colors, a plain text fragment
    /// and an emote fragment between two text fragments.
    fn page_fixture() -> serde_json::Value {
        json!({ "data": { "video": { "id": "100", "comments": {
            "edges": [
                { "cursor": "c1", "node": {
                    "id": "m1",
                    "commenter": { "id": "7", "login": "alice", "displayName": "Alice" },
                    "contentOffsetSeconds": 12,
                    "message": {
                        "fragments": [ { "text": "gg " },
                            { "text": null, "emote": { "id": "25", "token": "Kappa" } },
                            { "text": " \u{1f600}" } ],
                        "userBadges": [ { "setID": "moderator", "version": "1" },
                            { "setID": "sub" } ],
                        "userColor": "#B22222"
                    } } },
                { "cursor": "c2", "node": {
                    "id": "m2",
                    "commenter": { "id": "8", "login": "bob", "displayName": "Bob" },
                    "contentOffsetSeconds": 15,
                    "message": { "fragments": [ { "text": "hi" } ],
                        "userBadges": [], "userColor": null } } }
            ],
            "pageInfo": { "hasNextPage": true }
        } } } })
    }

    #[test]
    fn valid_page_parses_messages_emotes_and_cursor() {
        let parsed: GqlResponse =
            serde_json::from_value(page_fixture()).expect("the canned response deserializes");
        let page = vod_chat_page(parsed, 10);
        assert_eq!(page.comments.len(), 2, "both comments parse");
        let first = &page.comments[0];
        assert_eq!(first.offset_seconds, 12);
        assert_eq!(first.message.login, "alice");
        assert_eq!(first.message.display_name, "Alice");
        assert_eq!(first.message.color.as_deref(), Some("#B22222"));
        assert_eq!(first.message.text, "gg Kappa \u{1f600}");
        // The emote covers exactly its token in code points: "gg " is 3.
        assert_eq!(first.message.emotes.len(), 1);
        assert_eq!(first.message.emotes[0].id, "25");
        assert_eq!(
            (first.message.emotes[0].start, first.message.emotes[0].end),
            (3, 7)
        );
        // Badges pass through; a badge without a version gets "1".
        assert_eq!(first.message.badges.len(), 2);
        assert_eq!(first.message.badges[0].name, "moderator");
        assert_eq!(
            first.message.badges[1],
            model::chat::ChatBadge {
                name: "sub".to_owned(),
                version: "1".to_owned(),
            }
        );
        assert_eq!(first.message.ts_ms, 0, "replay places by offsetSeconds");
        assert_eq!(page.next_cursor.as_deref(), Some("o16"), "max offset + 1");
    }

    #[test]
    fn malformed_fields_degrade_to_defaults_without_losing_text() {
        let fixture = json!({"data": {"video": {"id": "100", "comments": {
            "edges": [
                {
                    "node": {
                        "id": "m1",
                        "contentOffsetSeconds": null,
                        "message": {"fragments": [{"text": null},
                            {"emote": {"token": "x"}}, {"text": "ok"}]}
                    }
                },
                {"node": null},
                {"node": {"message": {"fragments": [{"text": "idless"}]}}},
                {"node": {"id": "", "message": null}}
            ],
            "pageInfo": {"hasNextPage": false}
        }}}});
        let parsed: GqlResponse = serde_json::from_value(fixture).expect("odd JSON deserializes");
        let page = vod_chat_page(parsed, 0);
        assert_eq!(page.comments.len(), 1, "only the id-bearing node survives");
        let only = &page.comments[0];
        assert_eq!(
            only.offset_seconds, 0,
            "missing offset defaults to the start"
        );
        assert_eq!(
            only.message.text, "xok",
            "an idless emote still contributes its token"
        );
        assert!(
            only.message.emotes.is_empty(),
            "an emote without an id has no range"
        );
        assert_eq!(
            only.message.display_name, "",
            "missing user defaults to empty"
        );
        assert!(only.message.badges.is_empty());
        assert!(
            page.next_cursor.is_none(),
            "hasNextPage false ends the chat"
        );
    }

    #[test]
    fn empty_window_with_more_pages_still_advances_the_cursor() {
        let parsed: GqlResponse = serde_json::from_value(json!({ "data": { "video": {
            "id": "100", "comments": { "edges": [], "pageInfo": { "hasNextPage": true } }
        } } }))
        .expect("the canned response deserializes");
        let page = vod_chat_page(parsed, 1_000);
        assert!(page.comments.is_empty(), "an empty window has no comments");
        assert_eq!(
            page.next_cursor.as_deref(),
            Some("o1600"),
            "the jump crosses the gap"
        );
    }

    #[test]
    fn null_comments_and_missing_video_end_the_replay() {
        let parsed: GqlResponse = serde_json::from_value(
            json!({ "data": { "video": { "id": "100", "comments": null } } }),
        )
        .expect("null comments deserialize");
        let page = vod_chat_page(parsed, 10);
        assert!(page.comments.is_empty());
        assert!(
            page.next_cursor.is_none(),
            "past the end there is no next page"
        );
        let missing: GqlResponse = serde_json::from_value(json!({ "data": { "video": null } }))
            .expect("a null video deserializes");
        let page = vod_chat_page(missing, 0);
        assert!(page.comments.is_empty() && page.next_cursor.is_none());
    }

    #[test]
    fn extreme_offsets_saturate_instead_of_overflowing() {
        let parsed: GqlResponse = serde_json::from_value(json!({ "data": { "video": {
            "id": "100", "comments": { "edges": [
                { "node": { "id": "m1", "contentOffsetSeconds": i64::MAX,
                    "message": { "fragments": [ { "text": "late" } ] } } }
            ], "pageInfo": { "hasNextPage": true } }
        } } }))
        .expect("the canned response deserializes");
        let page = vod_chat_page(parsed, 0);
        assert_eq!(
            page.next_cursor,
            Some(format_cursor(i64::MAX)),
            "a hostile maximum offset saturates"
        );
        let empty: GqlResponse = serde_json::from_value(json!({ "data": { "video": {
            "id": "100", "comments": { "edges": [], "pageInfo": { "hasNextPage": true } }
        } } }))
        .expect("the canned response deserializes");
        let page = vod_chat_page(empty, i64::MAX);
        assert_eq!(
            page.next_cursor,
            Some(format_cursor(i64::MAX)),
            "an extreme anchor saturates"
        );
    }

    #[test]
    fn a_window_ending_before_the_anchor_still_advances() {
        // Observed endpoint behaviour: pages can start before the requested
        // offset; a pathological page that ends before it must not loop.
        let parsed: GqlResponse = serde_json::from_value(json!({ "data": { "video": {
            "id": "100", "comments": { "edges": [
                { "node": { "id": "m1", "contentOffsetSeconds": 5,
                    "message": { "fragments": [ { "text": "old" } ] } } }
            ], "pageInfo": { "hasNextPage": true } }
        } } }))
        .expect("the canned response deserializes");
        let page = vod_chat_page(parsed, 100);
        assert_eq!(page.comments.len(), 1);
        assert_eq!(
            page.next_cursor.as_deref(),
            Some("o101"),
            "the cursor never goes backwards"
        );
    }

    #[test]
    fn emote_fragments_without_a_token_use_their_text_and_emote_id() {
        // Observed response shape: the token lives in the fragment text and
        // the renderable id is `emoteID`; `id` is a compound position tag.
        let fixture = json!({"data": {"video": {"id": "100", "comments": {
            "edges": [
                { "node": { "id": "m1", "contentOffsetSeconds": 862,
                    "message": { "fragments": [
                        { "text": "SwiftRage",
                          "emote": { "id": "34;0;8", "emoteID": "34" } }
                    ] } } }
            ],
            "pageInfo": { "hasNextPage": false }
        } } } });
        let parsed: GqlResponse =
            serde_json::from_value(fixture).expect("the canned response deserializes");
        let page = vod_chat_page(parsed, 0);
        assert_eq!(page.comments.len(), 1);
        let only = &page.comments[0];
        assert_eq!(
            only.message.text, "SwiftRage",
            "the fragment text is the token"
        );
        assert_eq!(only.message.emotes.len(), 1);
        assert_eq!(
            only.message.emotes[0].id, "34",
            "emoteID is the renderable id"
        );
    }

    #[tokio::test]
    async fn vod_chat_sends_the_persisted_query_and_returns_the_page() {
        let stub = Stub::start().await;
        stub.push(200, &page_fixture().to_string());
        let page = stub
            .source()
            .vod_chat("100", 10)
            .await
            .expect("the stub page parses");
        assert_eq!(page.comments.len(), 2);
        assert_eq!(page.next_cursor.as_deref(), Some("o16"));
        assert_eq!(stub.request_count(), 1, "one GQL request per page");
    }

    #[tokio::test]
    async fn vod_chat_cursor_decodes_to_the_offset_form() {
        let stub = Stub::start().await;
        stub.push(200, &page_fixture().to_string());
        let page = stub
            .source()
            .vod_chat_cursor("100", Some("o10"))
            .await
            .expect("the stub page parses");
        assert_eq!(page.comments.len(), 2);
    }

    #[tokio::test]
    async fn bad_ids_and_cursors_are_refused_without_network() {
        let stub = Stub::start().await;
        let source = stub.source();
        for vod_id in ["", "abc", "1; DROP", "12 3"] {
            let error = source
                .vod_chat(vod_id, 0)
                .await
                .expect_err("non-numeric ids are refused");
            assert!(
                matches!(error, SourceError::NotFound),
                "{vod_id:?} -> {error}"
            );
        }
        let error = source
            .vod_chat_cursor("100", Some("bogus"))
            .await
            .expect_err("a malformed cursor is refused");
        assert!(matches!(error, SourceError::Other(_)), "{error}");
        assert_eq!(stub.request_count(), 0, "nothing is sent for refused input");
    }
}
