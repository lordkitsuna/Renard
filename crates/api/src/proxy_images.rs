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
pub fn proxy_image(
    image_url: Option<String>,
    proxy_base: &str,
    hash_secret: Option<&str>,
) -> Option<String> {
    let url = image_url?;
    Some(proxied_url(proxy_base, &url, hash_secret).unwrap_or(url))
}

/// [`proxy_image`] for an image of either service: Twitch CDN images
/// (`jtvnw.net`) go through the proxy's `/twitch` route, which serves those
/// hosts; everything else through the image route.
pub fn proxy_any_image(
    image_url: Option<String>,
    proxy_base: &str,
    hash_secret: Option<&str>,
) -> Option<String> {
    let url = image_url?;
    let twitch = url::Url::parse(&url)
        .ok()
        .and_then(|parsed| parsed.host_str().map(crate::twitch_hls::is_twitch_host))
        .unwrap_or(false);
    let proxied = if twitch {
        proxy::proxied_url_with_prefix(proxy_base, "/twitch", &url, hash_secret)
    } else {
        proxied_url(proxy_base, &url, hash_secret)
    };
    Some(proxied.unwrap_or(url))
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

#[cfg(test)]
mod tests {
    use super::proxy_any_image;

    const BASE: &str = "https://rp.example/proxy";

    #[test]
    fn twitch_images_take_the_twitch_route() {
        let twitch = proxy_any_image(
            Some("https://static-cdn.jtvnw.net/jtv_user_pictures/a-300x300.png".to_owned()),
            BASE,
            Some("secret"),
        )
        .expect("an image");
        assert!(
            twitch.starts_with("https://rp.example/proxy/twitch/jtv_user_pictures/"),
            "{twitch}"
        );
        assert!(twitch.contains("host=static-cdn.jtvnw.net"), "{twitch}");
        assert!(twitch.contains("qhash="), "signed: {twitch}");

        let youtube = proxy_any_image(Some("https://yt3.ggpht.com/avatar".to_owned()), BASE, None)
            .expect("an image");
        assert!(
            youtube.starts_with("https://rp.example/proxy/avatar"),
            "{youtube}"
        );
        assert!(youtube.contains("host=yt3.ggpht.com"), "{youtube}");

        assert_eq!(proxy_any_image(None, BASE, None), None);
        assert_eq!(
            proxy_any_image(Some("not a url".to_owned()), BASE, None).as_deref(),
            Some("not a url"),
            "a value that isn't a URL is kept"
        );
    }
}
