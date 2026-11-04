//! Proxies every media and image URL in a `Streams` payload and in search
//! items.

use model::search::ContentItem;
use model::streams::PipedStream;
use model::streams::PreviewFrames;
use model::streams::Streams;
use model::streams::Subtitle;
use proxy::proxied_url;

/// Returns a copy of `streams` with every media and image URL rewritten to
/// route through `proxy_base`. `proxy_url` is set to `proxy_base`; a URL that
/// `proxied_url` cannot rewrite (not https, no host) is kept as-is, and fields
/// that are not media URLs (`uploader_url`, `description`, ...) are left
/// untouched.
pub fn proxy_streams(streams: Streams, proxy_base: &str, hash_secret: Option<&str>) -> Streams {
    let mut result = streams;
    result.proxy_url = Some(proxy_base.to_string());
    proxy_field(&mut result.thumbnail_url, proxy_base, hash_secret);
    proxy_field(&mut result.uploader_avatar, proxy_base, hash_secret);
    proxy_field(&mut result.hls, proxy_base, hash_secret);
    proxy_field(&mut result.dash, proxy_base, hash_secret);
    for stream in &mut result.audio_streams {
        proxy_piped_stream(stream, proxy_base, hash_secret);
    }
    for stream in &mut result.video_streams {
        proxy_piped_stream(stream, proxy_base, hash_secret);
    }
    result.related_streams = result
        .related_streams
        .into_iter()
        .map(|stream| {
            match proxy_content_item(ContentItem::Stream(stream), proxy_base, hash_secret) {
                ContentItem::Stream(stream) => stream,
                _ => unreachable!("a stream item stays a stream item"),
            }
        })
        .collect();
    for subtitle in &mut result.subtitles {
        proxy_subtitle(subtitle, proxy_base, hash_secret);
    }
    for chapter in &mut result.chapters {
        proxy_field(&mut chapter.image, proxy_base, hash_secret);
    }
    for frames in &mut result.preview_frames {
        proxy_preview_frames(frames, proxy_base, hash_secret);
    }
    result
}

/// Rewrites `stream.url`, the only URL field of a stream variant.
fn proxy_piped_stream(stream: &mut PipedStream, proxy_base: &str, hash_secret: Option<&str>) {
    proxy_field(&mut stream.url, proxy_base, hash_secret);
}

/// Returns a copy of `item` with its thumbnail (and, for streams, the
/// uploader avatar) rewritten to route through `proxy_base`; a URL that
/// `proxied_url` cannot rewrite is kept as-is, and every other field is left
/// untouched.
pub fn proxy_content_item(
    item: ContentItem,
    proxy_base: &str,
    hash_secret: Option<&str>,
) -> ContentItem {
    match item {
        ContentItem::Stream(mut stream) => {
            proxy_field(&mut stream.thumbnail, proxy_base, hash_secret);
            proxy_field(&mut stream.uploader_avatar, proxy_base, hash_secret);
            ContentItem::Stream(stream)
        }
        ContentItem::Channel(mut channel) => {
            proxy_owned(&mut channel.thumbnail, proxy_base, hash_secret);
            ContentItem::Channel(channel)
        }
        ContentItem::Playlist(mut playlist) => {
            proxy_owned(&mut playlist.thumbnail, proxy_base, hash_secret);
            ContentItem::Playlist(playlist)
        }
    }
}

/// Rewrites the subtitle URL.
fn proxy_subtitle(subtitle: &mut Subtitle, proxy_base: &str, hash_secret: Option<&str>) {
    proxy_field(&mut subtitle.url, proxy_base, hash_secret);
}

/// Rewrites every frame URL of a preview-frames set.
fn proxy_preview_frames(frames: &mut PreviewFrames, proxy_base: &str, hash_secret: Option<&str>) {
    for url in &mut frames.urls {
        proxy_field(url, proxy_base, hash_secret);
    }
}

/// Rewrites one optional URL field, keeping the original value when
/// `proxied_url` cannot rewrite it.
fn proxy_field(field: &mut Option<String>, proxy_base: &str, hash_secret: Option<&str>) {
    let Some(mut original) = field.take() else {
        return;
    };
    proxy_owned(&mut original, proxy_base, hash_secret);
    *field = Some(original);
}

/// Rewrites one required URL field, keeping the original value when
/// `proxied_url` cannot rewrite it.
fn proxy_owned(field: &mut String, proxy_base: &str, hash_secret: Option<&str>) {
    let original = std::mem::take(field);
    *field = proxied_url(proxy_base, &original, hash_secret).unwrap_or(original);
}

#[cfg(test)]
mod tests {
    use super::*;
    use model::search::ChannelItem;
    use model::search::PlaylistItem;
    use model::streams::ChapterSegment;
    use model::streams::MetaInfo;
    use model::streams::StreamItem;

    const BASE: &str = "https://ex.com/proxy";

    /// A `Streams` with a value in every field `proxy_streams` may or may not
    /// rewrite.
    fn streams() -> Streams {
        Streams {
            thumbnail_url: Some("https://i.ytimg.com/vi/x/hq.jpg".to_string()),
            uploader_avatar: Some("https://yt3.example.com/a/abc".to_string()),
            hls: Some("https://example.com/hls.m3u8".to_string()),
            dash: Some("https://example.com/manifest.mpd".to_string()),
            uploader_url: Some("https://example.com/channel/xyz".to_string()),
            description: Some("https://not-media.example.org/x".to_string()),
            meta_info: vec![MetaInfo {
                urls: vec![Some("https://example.com/link".to_string())],
                ..MetaInfo::default()
            }],
            audio_streams: vec![PipedStream {
                url: Some("https://googlevideo.com/videoplayback?expire=1&sig=AB".to_string()),
                ..PipedStream::default()
            }],
            video_streams: vec![PipedStream {
                url: Some("https://googlevideo.com/videoplayback?expire=2&sig=CD".to_string()),
                ..PipedStream::default()
            }],
            related_streams: vec![StreamItem {
                url: Some("https://example.com/watch?v=x".to_string()),
                thumbnail: Some("https://i.ytimg.com/vi/y/hq.jpg".to_string()),
                uploader_avatar: Some("https://yt3.example.com/a/bcd".to_string()),
                ..StreamItem::default()
            }],
            subtitles: vec![Subtitle {
                url: Some("https://example.com/s.vtt".to_string()),
                ..Subtitle::default()
            }],
            chapters: vec![ChapterSegment {
                image: Some("https://i.ytimg.com/vi/x/frame0.jpg".to_string()),
                ..ChapterSegment::default()
            }],
            preview_frames: vec![PreviewFrames {
                urls: vec![Some("https://example.com/frames/0.jpg".to_string()), None],
                ..PreviewFrames::default()
            }],
            ..Streams::default()
        }
    }

    #[test]
    fn media_urls_are_proxied_and_metadata_is_kept() {
        let result = proxy_streams(streams(), BASE, Some("s"));

        let fields = [
            &result.thumbnail_url,
            &result.uploader_avatar,
            &result.hls,
            &result.dash,
            &result.audio_streams[0].url,
            &result.video_streams[0].url,
            &result.related_streams[0].thumbnail,
            &result.related_streams[0].uploader_avatar,
            &result.subtitles[0].url,
            &result.chapters[0].image,
            &result.preview_frames[0].urls[0],
        ];
        for field in fields {
            let value = field.as_ref().expect("a media field is set by the fixture");
            assert!(value.starts_with(BASE), "proxied: {value}");
            assert!(value.contains("qhash="), "a secret yields a qhash: {value}");
        }
        assert_eq!(
            result.proxy_url.as_deref(),
            Some(BASE),
            "proxyUrl is the base"
        );

        assert_eq!(
            result.uploader_url.as_deref(),
            Some("https://example.com/channel/xyz"),
            "uploaderUrl is not a media URL"
        );
        assert_eq!(
            result.description.as_deref(),
            Some("https://not-media.example.org/x"),
            "description is untouched"
        );
        assert_eq!(
            result.related_streams[0].url.as_deref(),
            Some("https://example.com/watch?v=x"),
            "a related stream URL is untouched"
        );
        assert_eq!(
            result.meta_info[0].urls[0].as_deref(),
            Some("https://example.com/link"),
            "metaInfo URLs are untouched"
        );
        assert_eq!(
            result.preview_frames[0].urls[1], None,
            "a missing frame URL stays missing"
        );
    }

    #[test]
    fn an_unproxyable_url_is_kept_as_is() {
        let streams = Streams {
            thumbnail_url: Some("http://example.com/x".to_string()),
            ..Streams::default()
        };
        let result = proxy_streams(streams, BASE, None);
        assert_eq!(
            result.thumbnail_url.as_deref(),
            Some("http://example.com/x"),
            "http is not proxied, the original is kept"
        );
        assert_eq!(result.proxy_url.as_deref(), Some(BASE));
    }

    #[test]
    fn without_secret_there_is_no_qhash() {
        let result = proxy_streams(streams(), BASE, None);
        let value = result
            .thumbnail_url
            .as_deref()
            .expect("the thumbnail is proxied");
        assert!(
            !value.contains("qhash"),
            "no secret, no qhash pair: {value}"
        );
        assert!(value.contains("host="), "the host pair is kept: {value}");
    }

    #[test]
    fn a_stream_item_proxies_thumbnail_and_avatar() {
        let item = ContentItem::Stream(StreamItem {
            thumbnail: Some("https://i.ytimg.com/vi/x/hq.jpg".to_string()),
            uploader_avatar: Some("https://yt3.example.com/a/abc".to_string()),
            url: Some("https://example.com/watch?v=x".to_string()),
            ..StreamItem::default()
        });
        let ContentItem::Stream(result) = proxy_content_item(item, BASE, Some("s")) else {
            unreachable!("a stream item stays a stream item");
        };
        for field in [&result.thumbnail, &result.uploader_avatar] {
            let value = field
                .as_ref()
                .expect("the media field is set by the fixture");
            assert!(value.starts_with(BASE), "proxied: {value}");
            assert!(value.contains("qhash="), "a secret yields a qhash: {value}");
        }
        assert_eq!(
            result.url.as_deref(),
            Some("https://example.com/watch?v=x"),
            "a stream URL is untouched"
        );
    }

    #[test]
    fn a_channel_item_proxies_its_thumbnail() {
        let item = ContentItem::Channel(ChannelItem {
            thumbnail: "https://yt3.example.com/a/abc".to_string(),
            url: "/channel/UCxyz".to_string(),
            r#type: "channel".to_string(),
            ..ChannelItem::default()
        });
        let ContentItem::Channel(result) = proxy_content_item(item, BASE, Some("s")) else {
            unreachable!("a channel item stays a channel item");
        };
        assert!(
            result.thumbnail.starts_with(BASE),
            "proxied: {}",
            result.thumbnail
        );
        assert!(
            result.thumbnail.contains("qhash="),
            "a secret yields a qhash: {}",
            result.thumbnail
        );
        assert_eq!(result.url, "/channel/UCxyz", "a channel URL is untouched");
    }

    #[test]
    fn a_playlist_item_proxies_its_thumbnail() {
        let item = ContentItem::Playlist(PlaylistItem {
            thumbnail: "https://i.ytimg.com/vi/x/playlist.jpg".to_string(),
            url: "/playlist?list=PLxyz".to_string(),
            r#type: "playlist".to_string(),
            ..PlaylistItem::default()
        });
        let ContentItem::Playlist(result) = proxy_content_item(item, BASE, Some("s")) else {
            unreachable!("a playlist item stays a playlist item");
        };
        assert!(
            result.thumbnail.starts_with(BASE),
            "proxied: {}",
            result.thumbnail
        );
        assert!(
            result.thumbnail.contains("qhash="),
            "a secret yields a qhash: {}",
            result.thumbnail
        );
        assert_eq!(
            result.url, "/playlist?list=PLxyz",
            "a playlist URL is untouched"
        );
    }
}
