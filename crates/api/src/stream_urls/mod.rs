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
mod tests;
