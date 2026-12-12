//! Artwork for Twitch items in the media-server routes (lib-4): the live
//! preview at fixed sizes, built from the channel login and signed for the
//! proxy's `/twitch` route. A `{width}x{height}` template can't be offered:
//! the proxy signs the upstream path, so a client-filled size would break
//! the signature.

use crate::proxy_images::proxy_any_image;

/// The preview sizes offered, smallest first; the middle one is
/// `thumbnail`.
pub(crate) const PREVIEW_SIZES: [(u32, u32); 3] = [(320, 180), (640, 360), (1280, 720)];
/// Twitch refreshes live previews every few minutes at a fixed address; a
/// bucket of this many milliseconds in the URL keeps caches from serving an
/// old frame for longer.
const PREVIEW_BUCKET_MS: i64 = 300_000;

/// The live preview of `login` at each of [`PREVIEW_SIZES`] as
/// `[{url, width, height}]`, proxied and signed.
pub(crate) fn live_thumbnails(
    login: &str,
    now_ms: i64,
    proxy_base: &str,
    hash_secret: Option<&str>,
) -> Vec<serde_json::Value> {
    let bucket = now_ms / PREVIEW_BUCKET_MS;
    PREVIEW_SIZES
        .iter()
        .filter_map(|(width, height)| {
            let upstream = format!(
                "https://static-cdn.jtvnw.net/previews-ttv/live_user_{login}-{width}x{height}.jpg?t={bucket}"
            );
            let url = proxy_any_image(Some(upstream), proxy_base, hash_secret)?;
            Some(serde_json::json!({ "url": url, "width": width, "height": height }))
        })
        .collect()
}

/// A finished broadcast's VOD thumbnail at each of [`PREVIEW_SIZES`] (lib-5),
/// from Twitch's `{width}x{height}` template, proxied and signed. A
/// template outside the Twitch CDN gives none.
pub(crate) fn vod_thumbnails(
    template: &str,
    proxy_base: &str,
    hash_secret: Option<&str>,
) -> Vec<serde_json::Value> {
    if !template.starts_with("https://static-cdn.jtvnw.net/")
        || !template.contains("{width}x{height}")
    {
        return Vec::new();
    }
    PREVIEW_SIZES
        .iter()
        .filter_map(|(width, height)| {
            let upstream = template.replace("{width}x{height}", &format!("{width}x{height}"));
            let url = proxy_any_image(Some(upstream), proxy_base, hash_secret)?;
            Some(serde_json::json!({ "url": url, "width": width, "height": height }))
        })
        .collect()
}

/// The `thumbnail` of a set of [`live_thumbnails`]: the 640x360 one.
pub(crate) fn main_thumbnail(thumbnails: &[serde_json::Value]) -> serde_json::Value {
    thumbnails
        .get(1)
        .map(|thumb| thumb["url"].clone())
        .unwrap_or(serde_json::Value::Null)
}

/// Whether `login` is safe to put into a preview URL path.
pub(crate) fn usable_login(login: &str) -> bool {
    !login.is_empty()
        && login.len() <= 25
        && login
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previews_are_sized_signed_and_bucketed() {
        let thumbs = live_thumbnails("some_login", 600_000, "https://rp.example/proxy", Some("k"));
        assert_eq!(thumbs.len(), 3);
        let middle = main_thumbnail(&thumbs);
        let url = middle.as_str().expect("a URL");
        assert!(
            url.starts_with(
                "https://rp.example/proxy/twitch/previews-ttv/live_user_some_login-640x360.jpg"
            ),
            "{url}"
        );
        assert!(url.contains("t=2") && url.contains("qhash="), "{url}");
        assert_eq!(thumbs[0]["width"], 320);
        assert_eq!(thumbs[2]["height"], 720);
        let later = live_thumbnails("some_login", 900_000, "https://rp.example/proxy", Some("k"));
        assert_ne!(
            main_thumbnail(&later),
            middle,
            "a new bucket changes the URL"
        );
    }

    #[test]
    fn vod_templates_are_filled_and_checked() {
        let thumbs = vod_thumbnails(
            "https://static-cdn.jtvnw.net/cf_vods/abc/thumb/thumb0-{width}x{height}.jpg",
            "https://rp.example/proxy",
            None,
        );
        assert_eq!(thumbs.len(), 3);
        let url = main_thumbnail(&thumbs);
        assert!(
            url.as_str().is_some_and(
                |url| url.contains("/proxy/twitch/cf_vods/abc/thumb/thumb0-640x360.jpg")
            ),
            "{url}"
        );
        assert!(
            vod_thumbnails(
                "https://vod-secure.twitch.tv/_404/404_processing_{width}x{height}.png",
                "https://rp.example/proxy",
                None
            )
            .is_empty(),
            "the processing placeholder is no thumbnail"
        );
    }

    #[test]
    fn only_plain_logins_are_used() {
        assert!(usable_login("abc_123"));
        assert!(!usable_login(""));
        assert!(!usable_login("../etc"));
        assert!(!usable_login("a b"));
    }
}
