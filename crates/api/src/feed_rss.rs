//! The Atom RSS variant of the feed routes: hand-built XML with a pure
//! escaping function and a content filter for the `filter` query parameter.

use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use model::streams::StreamItem;

/// One Atom feed document for the given title and entries, with the
/// `application/atom+xml` content type.
pub(crate) fn atom_feed(title: String, entries: Vec<StreamItem>) -> Response {
    let mut xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <feed xmlns=\"http://www.w3.org/2005/Atom\">\n  <title>{}</title>\n",
        escape_xml(&title)
    );
    for entry in &entries {
        xml.push_str(&atom_entry(entry));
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

/// One `<entry>` of an Atom feed.
fn atom_entry(item: &StreamItem) -> String {
    format!(
        "  <entry>\n    <title>{}</title>\n    <link href=\"{}\" />\n    <id>{}</id>\n    <updated>{}</updated>\n    <content type=\"html\">{}</content>\n  </entry>\n",
        escape_xml(item.title.as_deref().unwrap_or_default()),
        escape_xml(item.url.as_deref().unwrap_or_default()),
        escape_xml(item.url.as_deref().unwrap_or_default()),
        escape_xml(item.uploaded_date.as_deref().unwrap_or_default()),
        escape_xml(item.short_description.as_deref().unwrap_or_default())
    )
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
