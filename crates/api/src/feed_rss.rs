//! The Atom RSS variant of the feed routes: hand-built XML with a pure
//! escaping function and a content filter for the `filter` query parameter.

use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use model::playlist::Playlist;
use model::search::ContentItem;
use model::streams::StreamItem;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc2822;
use time::format_description::well_known::Rfc3339;

/// One Atom feed document for the given title and entries, with the
/// `application/atom+xml` content type.
pub(crate) fn atom_feed(title: String, entries: Vec<StreamItem>, base: &str) -> Response {
    let mut xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <feed xmlns=\"http://www.w3.org/2005/Atom\">\n  <title>{}</title>\n",
        escape_xml(&title)
    );
    for entry in &entries {
        xml.push_str(&atom_entry(entry, base));
    }
    xml.push_str("</feed>\n");
    match Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/atom+xml")
        .body(axum::body::Body::from(xml))
    {
        Ok(response) => response,
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/// One RSS 2.0 playlist feed, with the `application/atom+xml` content type
/// and the `public, s-maxage=600` cache control header upstream uses for
/// `GET /rss/playlists/{id}`. The playlist page link and the item links are
/// absolute, built from the public base URL, and the item entries come from
/// the playlist's related streams.
pub(crate) fn rss_playlist_feed(playlist: &Playlist, id: &str, base: &str) -> Response {
    let name = playlist.name.as_deref().unwrap_or_default();
    let uploader = playlist.uploader.as_deref().unwrap_or_default();
    let link = format!("{base}/playlist?list={id}");
    let mut xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <rss version=\"2.0\">\n\
         <channel>\n\
         <title>{}</title>\n\
         <author>{}</author>\n\
         <description>{}</description>\n\
         <link>{}</link>\n\
         <pubDate>{}</pubDate>\n",
        escape_xml(name),
        escape_xml(uploader),
        escape_xml(&format!("{name} - Piped")),
        escape_xml(&link),
        rss_pub_date()
    );
    for item in &playlist.related_streams {
        if let ContentItem::Stream(stream) = item {
            xml.push_str(&rss_playlist_entry(stream, base));
        }
    }
    xml.push_str("</channel>\n</rss>\n");
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/atom+xml")
        .header(header::CACHE_CONTROL, "public, s-maxage=600")
        .body(axum::body::Body::from(xml))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// One `<item>` of an RSS 2.0 playlist feed, with an absolute link built
/// from the public base URL.
fn rss_playlist_entry(stream: &StreamItem, base: &str) -> String {
    let url = stream.url.clone().unwrap_or_default();
    let url = format!("{base}{url}");
    format!(
        "<item>\n\
         <author>{}</author>\n\
         <link>{}</link>\n\
         <guid>{}</guid>\n\
         <title>{}</title>\n\
         </item>\n",
        escape_xml(stream.uploader_name.as_deref().unwrap_or_default()),
        escape_xml(&url),
        escape_xml(&url),
        escape_xml(stream.title.as_deref().unwrap_or_default())
    )
}

/// The current UTC time in RSS 2.0 (RFC 822) format, for the channel
/// `<pubDate>`.
fn rss_pub_date() -> String {
    let now = OffsetDateTime::now_utc();
    now.format(&Rfc2822)
        .unwrap_or_else(|_| "Thu, 1 Jan 1970 00:00:00 GMT".to_string())
}

/// One `<entry>` of an Atom feed, with an absolute link and id built from
/// the public base URL.
fn atom_entry(item: &StreamItem, base: &str) -> String {
    let url = format!("{}{}", base, item.url.as_deref().unwrap_or_default());
    format!(
        "  <entry>\n    <title>{}</title>\n    <link href=\"{}\" />\n    <id>{}</id>\n    <updated>{}</updated>\n    <content type=\"html\">{}</content>\n  </entry>\n",
        escape_xml(item.title.as_deref().unwrap_or_default()),
        escape_xml(&url),
        escape_xml(&url),
        escape_xml(&atom_updated(item)),
        escape_xml(item.short_description.as_deref().unwrap_or_default())
    )
}

/// The `<updated>` of an entry: the upload time as RFC 3339, the date form
/// Atom requires, when it is known; else the item's display date.
fn atom_updated(item: &StreamItem) -> String {
    let nanos = i128::from(item.uploaded) * 1_000_000;
    let formatted = OffsetDateTime::from_unix_timestamp_nanos(nanos)
        .ok()
        .filter(|_| item.uploaded > 0)
        .and_then(|at| at.format(&Rfc3339).ok());
    formatted.unwrap_or_else(|| item.uploaded_date.clone().unwrap_or_default())
}

/// The XML-escaped form of `text` (`&`, `<`, `>`, `"` and `'`).
pub(crate) fn escape_xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(character),
        }
    }
    out
}

/// The items kept by the feed's `filter`: "videos" keeps regular videos only,
/// "shorts" keeps shorts only, anything else keeps everything.
pub(crate) fn apply_filter(
    items: impl IntoIterator<Item = StreamItem>,
    filter: Option<&str>,
) -> impl Iterator<Item = StreamItem> {
    let filter = filter.unwrap_or("");
    items.into_iter().filter(move |item| match filter {
        "videos" => !item.is_short,
        "shorts" => item.is_short,
        _ => true,
    })
}

#[cfg(test)]
#[path = "feed_rss_tests.rs"]
mod tests;
