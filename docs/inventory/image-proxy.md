# Inventory: image-proxy helpers (3.12b)

Private image-proxy URL helpers in crates/api route modules (bodies verified byte-identical with diff):
- channel.rs:156 proxy_channel (Channel, &str, Option<&str>) -> Channel — unique
- channel.rs:166 proxy_image (Option<String>, &str, Option<&str>) -> Option<String> — byte-identical to playlist.rs:102
- channel.rs:176 proxy_page (StreamsPage, ...) -> StreamsPage — byte-identical to playlist.rs:112
- channel.rs:183 proxy_tab_page (ChannelTabPage, ...) -> ChannelTabPage — unique
- channel.rs:194 proxy_items (Vec<ContentItem>, ...) -> Vec<ContentItem> — byte-identical to playlist.rs:119
- playlist.rs:91 proxy_playlist (Playlist, ...) -> Playlist — unique
- comments.rs:68 proxy_page (CommentsPage, ...) -> CommentsPage — distinct behaviour from the StreamsPage proxy_page (different type, different field)
- comments.rs:79 proxy_comment (Comment, ...) -> Comment — unique
- comments.rs:87 proxy_image (&str, ...) -> String — distinct from the Option version (different signature, different fallback expression)
- search.rs:110 proxy_result (SearchResult, ...) -> SearchResult — unique (wraps stream_urls::proxy_content_item)
Untouched: stream_urls/mod.rs pub proxy_streams / proxy_content_item (already shared, single home) and the dearrow.rs inline `rewrite` closure (in-handler, not a private fn).
→ proxy_images.rs gets 10 pub(crate) fns, one per distinct behaviour; name clashes resolved as proxy_streams_page / proxy_comments_page / proxy_image_str (bodies unchanged apart from the fn name and the one internal call inside proxy_comment).

Gotcha: `ProxyImage`'s Display is `{base}/x/img/{path}?host={h}` — proxy assertions in tests
must check the `src=` prefix, not the whole URL.
