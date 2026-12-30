# Inventory: comments (rustypipe 0.11.4)
Source: rustypipe as vendored before the switch to our fork (paths below are from then). APIs (all verified):
- `RustyPipeQuery::video_details(video_id) -> VideoDetails` — vendor/rustypipe/src/client/video_details.rs:34; `VideoDetails.top_comments: Paginator<Comment>` (:687), `visitor_data: Option<String>` (:693).
- `RustyPipeQuery::video_comments(ctoken, visitor_data: Option<&str>) -> Paginator<Comment>` — vendor/rustypipe/src/client/video_details.rs:57 (same call serves nextpage and replies).
- `Paginator { count: Option<u64>, ctoken: Option<String>, visitor_data, endpoint }` — vendor/rustypipe/src/model/paginator.rs:14.
- `Comment` — vendor/rustypipe/src/model/mod.rs:761; fields: id: String, text: RichText, author: Option<ChannelTag>, publish_date_txt: String, like_count: Option<u32>, reply_count: u32, replies: Paginator<Comment>, by_owner: bool, pinned: bool, hearted: bool. `ChannelTag` (:714): id, name, avatar: Vec<Thumbnail>, verification: Verification. `Verification::verified()` (:753). `RichText` → HTML via `rustypipe::model::richtext::ToHtml`.
Model (crates/model/src/comments.rs, serde camelCase):
- `Comment { author: String, thumbnail: String, comment_id: String, comment_text: Option<String>, commented_time: String, commentor_url: String, replies_page: Option<String>, like_count: i64, reply_count: i64, hearted: bool, pinned: bool, verified: bool, creator_replied: bool, channel_owner: bool }`.
- `CommentsPage { comments: Vec<Comment>, nextpage: Option<String>, disabled: bool, comment_count: i64 }`.
- JSON keys (LibreTube/Piped): comments, nextpage, disabled, commentCount.
- LibreTube requires non-null (must serialize, empty string not null): author, commentId, commentedTime, commentorUrl, hearted, likeCount, pinned, thumbnail, verified, replyCount.
Extractor trait: `comments(&self, video_id: &VideoId) -> CommentsPage`, `comments_next(&self, video_id: &VideoId, nextpage: &str) -> CommentsPage`; all 6 implementors (stubs return NotFound).
RustyPipe mapping (comments_convert):
- comments: `video_details` → `top_comments`; ctoken None → `CommentsPage { comments: [], nextpage: None, disabled: true, comment_count: 0 }`; else `video_comments(ctoken, visitor_data)`, commentCount = count as i64 else -1.
- comments_next: `decode_next` → `video_comments(ctoken, None)`, commentCount = -1, disabled = false.
- Per-comment: author = author.name or ""; thumbnail = best_thumbnail(avatars) or ""; commentId = id; commentText = text.to_html() (None if empty); commentedTime = publish_date_txt; commentorUrl = "/channel/{author.id}" or ""; repliesPage = replies.ctoken via encode_next (None if no ctoken); likeCount = like_count or 0; replyCount = reply_count; hearted, pinned; verified = author.verification.verified(); channelOwner = by_owner; creatorReplied = false (rustypipe has no field — hardcode).
- Replies use the same comments_next route; repliesPage is another nextpage token.
Cache: comments + comments_next fresh 10 min, stale 24h; first-page key = VideoId, next key = ChannelNextKey (id + nextpage, doc comment updated).
cache_layer.rs (288 lines) exceeds 300 once comments land → split per "Split method" (per-method impl blocks by topic into sibling files) before adding comments.
First-page token (decisions-e): every anonymous `/streams` fetch that reads `video_details` keeps `top_comments.ctoken` + `visitor_data` per video id (`extractor::comment_tokens`, moka, 10 min, at most 2000 ids; no token = nothing kept). `comments` uses a kept token directly (one request instead of two) and falls back to the details fetch when there is none or YouTube refuses it (a throttled answer is returned as is). Signed-in fetches (`get_watch`) keep nothing.
