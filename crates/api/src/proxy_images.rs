//! Image-proxy URL rewriting shared by the route modules: every helper
//! returns a copy of its value with the image URLs rewritten to route
//! through the proxy, keeping URLs that `proxied_url` cannot rewrite.

use proxy::proxied_url;

use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::{Comment, CommentsPage};
use model::playlist::Playlist;
use model::search::{ContentItem, SearchResult};

use crate::stream_urls::proxy_content_item;

/// Returns a copy of `channel` with its avatar and banner proxied and every
/// related stream proxied.
pub(crate) fn proxy_channel(
    channel: Channel,
    proxy_base: &str,
    hash_secret: Option<&str>,
) -> Channel {
    let mut channel = channel;
    channel.avatar_url = proxy_image(channel.avatar_url, proxy_base, hash_secret);
    channel.banner_url = proxy_image(channel.banner_url, proxy_base, hash_secret);
    channel.related_streams = proxy_items(channel.related_streams, proxy_base, hash_secret);
    channel
}

/// Returns a copy of `image_url` rewritten to route through the proxy; a URL
/// that `proxied_url` cannot rewrite is kept as-is.
pub(crate) fn proxy_image(
    image_url: Option<String>,
    proxy_base: &str,
    hash_secret: Option<&str>,
) -> Option<String> {
    let url = image_url?;
    Some(proxied_url(proxy_base, &url, hash_secret).unwrap_or(url))
}

/// Returns a copy of `page` with every stream proxied.
pub(crate) fn proxy_streams_page(
    page: StreamsPage,
    proxy_base: &str,
    hash_secret: Option<&str>,
) -> StreamsPage {
    let mut page = page;
    page.related_streams = proxy_items(page.related_streams, proxy_base, hash_secret);
    page
}

/// Returns a copy of `page` with every content item proxied.
pub(crate) fn proxy_tab_page(
    page: ChannelTabPage,
    proxy_base: &str,
    hash_secret: Option<&str>,
) -> ChannelTabPage {
    let mut page = page;
    page.content = proxy_items(page.content, proxy_base, hash_secret);
    page
}

/// Returns `items` with every item's image proxied.
pub(crate) fn proxy_items(
    items: Vec<ContentItem>,
    proxy_base: &str,
    hash_secret: Option<&str>,
) -> Vec<ContentItem> {
    items
        .into_iter()
        .map(|item| proxy_content_item(item, proxy_base, hash_secret))
        .collect()
}

/// Returns a copy of `playlist` with its thumbnail, banner and uploader
/// avatar proxied and every related stream proxied.
pub(crate) fn proxy_playlist(
    playlist: Playlist,
    proxy_base: &str,
    hash_secret: Option<&str>,
) -> Playlist {
    let mut playlist = playlist;
    playlist.thumbnail_url = proxy_image(playlist.thumbnail_url, proxy_base, hash_secret);
    playlist.banner_url = proxy_image(playlist.banner_url, proxy_base, hash_secret);
    playlist.uploader_avatar = proxy_image(playlist.uploader_avatar, proxy_base, hash_secret);
    playlist.related_streams = proxy_items(playlist.related_streams, proxy_base, hash_secret);
    playlist
}

/// Returns a copy of `page` with every comment's author avatar proxied.
pub(crate) fn proxy_comments_page(
    page: CommentsPage,
    proxy_base: &str,
    hash_secret: Option<&str>,
) -> CommentsPage {
    let mut page = page;
    page.comments = page
        .comments
        .into_iter()
        .map(|comment| proxy_comment(comment, proxy_base, hash_secret))
        .collect();
    page
}

/// Returns a copy of `comment` with its author's avatar proxied.
pub(crate) fn proxy_comment(
    comment: Comment,
    proxy_base: &str,
    hash_secret: Option<&str>,
) -> Comment {
    let mut comment = comment;
    comment.thumbnail = proxy_image_str(&comment.thumbnail, proxy_base, hash_secret);
    comment
}

/// Returns a copy of `image_url` rewritten to route through the proxy; a URL
/// that `proxied_url` cannot rewrite is kept as-is.
pub(crate) fn proxy_image_str(
    image_url: &str,
    proxy_base: &str,
    hash_secret: Option<&str>,
) -> String {
    proxied_url(proxy_base, image_url, hash_secret).unwrap_or_else(|| image_url.to_owned())
}

/// Returns a copy of `result` with every item's image proxied.
pub(crate) fn proxy_result(
    result: SearchResult,
    proxy_base: &str,
    hash_secret: Option<&str>,
) -> SearchResult {
    let mut result = result;
    result.items = result
        .items
        .into_iter()
        .map(|item| proxy_content_item(item, proxy_base, hash_secret))
        .collect();
    result
}
