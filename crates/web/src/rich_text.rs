//! Descriptions and comments as safe markup with working links (12-07).
//!
//! The extractor hands both over as rustypipe's small HTML form (`to_html`):
//! escaped text, `<br>` for line breaks, `<b>`/`<i>`/`<s>` styling and
//! `<a href="...">text</a>` links. Instead of escaping that (which showed
//! the tags as text), it is read here token by token and rebuilt with maud:
//! only text, line breaks and links survive, every value escaped again.
//!
//! Links: YouTube links become this site's YouTube-style paths (which
//! redirect into `/ui/`); a timestamp of the video on the page also carries
//! `data-seek`, so the player seeks in place; other http(s) links open in
//! a new tab without referrer; anything else stays text. Bare `m:ss` /
//! `h:mm:ss` timestamps in text become seek links too.

use maud::{Markup, html};

use crate::urlenc::url_encode;

/// One piece of the parsed HTML.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Piece {
    Text(String),
    Break,
    Link { href: String, text: String },
}

/// Decodes the entities rustypipe (and plain HTML) uses.
fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#x27;", "'")
        .replace("&#39;", "'")
        .replace("&nbsp;", "\u{a0}")
        .replace("&amp;", "&")
}

/// Text without any tags.
fn strip_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out
}

/// The `href` value of an opening `<a ...>` tag.
fn href_of(tag: &str) -> Option<String> {
    let at = tag.find("href=\"")? + "href=\"".len();
    let end = tag[at..].find('"')?;
    Some(unescape(&tag[at..at + end]))
}

/// The pieces of rustypipe's HTML: text, breaks and links; every other tag
/// is dropped (its text kept).
fn pieces(html: &str) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    let push_text = |out: &mut Vec<Piece>, text: String| {
        if text.is_empty() {
            return;
        }
        if let Some(Piece::Text(last)) = out.last_mut() {
            last.push_str(&text);
        } else {
            out.push(Piece::Text(text));
        }
    };
    let mut rest = html;
    while !rest.is_empty() {
        let Some(open) = rest.find('<') else {
            push_text(&mut out, unescape(rest));
            break;
        };
        push_text(&mut out, unescape(&rest[..open]));
        rest = &rest[open..];
        let Some(close) = rest.find('>') else {
            // A stray '<' without an end: the rest is text.
            push_text(&mut out, unescape(rest));
            break;
        };
        let tag = &rest[..=close];
        let lower = tag.to_ascii_lowercase();
        if lower.starts_with("<br") {
            out.push(Piece::Break);
            rest = &rest[close + 1..];
        } else if lower.starts_with("<a ") {
            let after = &rest[close + 1..];
            let end = after
                .to_ascii_lowercase()
                .find("</a>")
                .unwrap_or(after.len());
            let text = unescape(&strip_tags(&after[..end]));
            match href_of(tag) {
                Some(href) => out.push(Piece::Link { href, text }),
                None => push_text(&mut out, text),
            }
            rest = after.get(end + "</a>".len()..).unwrap_or("");
        } else {
            rest = &rest[close + 1..];
        }
    }
    out
}

/// Where a link goes on this site: `(href, seek, external)` — `seek` set
/// when it is a timestamp of `video` (the page's own video), `external`
/// when it leaves the site (a new tab). `None`: not a link we keep (no
/// http(s)).
fn target(url: &str, video: &str) -> Option<(String, Option<u64>, bool)> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let (host, path) = match rest.find(['/', '?', '#']) {
        Some(at) => (&rest[..at], &rest[at..]),
        None => (rest, "/"),
    };
    let host = host.to_ascii_lowercase();
    let youtube = matches!(
        host.as_str(),
        "youtube.com" | "www.youtube.com" | "m.youtube.com" | "music.youtube.com"
    );
    let query_of = |path: &str| {
        path.split_once('?')
            .map(|(_, query)| query.split('#').next().unwrap_or("").to_owned())
            .unwrap_or_default()
    };
    let param = |query: &str, name: &str| {
        query
            .split('&')
            .find_map(|pair| pair.strip_prefix(&format!("{name}=")).map(str::to_owned))
    };
    let watch = |id: &str, t: Option<u64>| {
        let href = match t {
            Some(t) => format!("/watch?v={}&t={t}", url_encode(id)),
            None => format!("/watch?v={}", url_encode(id)),
        };
        let seek = t.filter(|_| id == video);
        (href, seek, false)
    };
    if host == "youtu.be" {
        let id = path
            .trim_start_matches('/')
            .split(['?', '#'])
            .next()
            .unwrap_or("");
        let t = param(&query_of(path), "t").and_then(|t| crate::youtube_urls::parse_time_spec(&t));
        return Some(watch(id, t));
    }
    if youtube {
        if path.starts_with("/watch") {
            let query = query_of(path);
            if let Some(id) = param(&query, "v") {
                let t = param(&query, "t").and_then(|t| crate::youtube_urls::parse_time_spec(&t));
                return Some(watch(&id, t));
            }
        }
        // fix-channel-links: `/channel/`, `/c/` and `/user/` are Piped JSON
        // routes here, so a link kept as-is opened raw JSON. A channel id
        // goes to the web channel page; a legacy name has no web page
        // (YouTube's own resolution of it), so it opens on YouTube.
        let segments: Vec<&str> = path
            .split(['?', '#'])
            .next()
            .unwrap_or("")
            .split('/')
            .filter(|part| !part.is_empty())
            .collect();
        match segments.first().copied() {
            Some("channel") => {
                return segments
                    .get(1)
                    .filter(|id| api::valid_channel_id(id))
                    .map(|id| (format!("/ui/channel/{id}"), None, false))
                    .or_else(|| Some((url.to_owned(), None, true)));
            }
            Some("c" | "user") => return Some((url.to_owned(), None, true)),
            _ => {}
        }
        // Every other YouTube page has a YouTube-style path here; a path
        // the browser would read as another host (`//evil.example`,
        // `/\evil.example`) stays the external YouTube link it claims to be.
        if crate::card::safe_href(path).is_none() || path.contains('\\') {
            return Some((url.to_owned(), None, true));
        }
        return Some((path.to_owned(), None, false));
    }
    Some((url.to_owned(), None, true))
}

/// One link: internal (same tab), a seek link of the page's video, or
/// external (new tab, no referrer, nofollow).
fn link(url: &str, text: &str, video: &str) -> Markup {
    match target(url, video) {
        Some((href, Some(seek), _)) => html! {
            a href=(href) data-seek=(seek) data-seek-video=(video) { (text) }
        },
        Some((href, None, false)) => html! { a href=(href) { (text) } },
        Some((href, None, true)) => html! {
            a href=(href) target="_blank" rel="noopener noreferrer nofollow" { (text) }
        },
        None => html! { (text) },
    }
}

/// The byte ranges and seconds of bare `m:ss` / `h:mm:ss` timestamps in
/// `text` (bounded by non-digits and non-colons; minutes and seconds
/// below 60 after the first part).
fn timestamps(text: &str) -> Vec<(usize, usize, u64)> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let boundary = i == 0 || !(bytes[i - 1].is_ascii_digit() || bytes[i - 1] == b':');
        if !(boundary && bytes[i].is_ascii_digit()) {
            i += 1;
            continue;
        }
        let mut parts: Vec<u64> = Vec::new();
        let mut j = i;
        loop {
            let start = j;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            let digits = &text[start..j];
            let valid_len = if parts.is_empty() {
                (1..=2).contains(&digits.len())
            } else {
                digits.len() == 2
            };
            if !valid_len {
                parts.clear();
                break;
            }
            parts.push(digits.parse().unwrap_or(0));
            if parts.len() < 3
                && j + 1 < bytes.len()
                && bytes[j] == b':'
                && bytes[j + 1].is_ascii_digit()
            {
                j += 1;
                continue;
            }
            break;
        }
        let ends_clean = j >= bytes.len() || !(bytes[j].is_ascii_digit() || bytes[j] == b':');
        if parts.len() >= 2 && ends_clean && parts[1..].iter().all(|part| *part < 60) {
            let seconds = parts.iter().fold(0, |total, part| total * 60 + part);
            found.push((i, j, seconds));
            i = j;
        } else {
            i = j.max(i + 1);
        }
    }
    found
}

/// Plain text with its bare timestamps as seek links (within `duration`
/// seconds when known).
fn text_with_timestamps(text: &str, video: &str, duration: Option<u64>) -> Markup {
    let stamps: Vec<(usize, usize, u64)> = timestamps(text)
        .into_iter()
        .filter(|(_, _, seconds)| duration.is_none_or(|duration| *seconds <= duration))
        .collect();
    let mut parts: Vec<Markup> = Vec::new();
    let mut at = 0;
    for (start, end, seconds) in stamps {
        parts.push(html! { (&text[at..start]) });
        parts.push(html! {
            a href=(format!("/watch?v={}&t={seconds}", url_encode(video)))
                data-seek=(seconds) data-seek-video=(video) { (&text[start..end]) }
        });
        at = end;
    }
    parts.push(html! { (&text[at..]) });
    html! { @for part in parts { (part) } }
}

/// rustypipe HTML (a description or a comment) as safe markup for the
/// page of `video` (`duration` in seconds when known).
pub(crate) fn rich_markup(source: &str, video: &str, duration: Option<u64>) -> Markup {
    html! {
        @for piece in pieces(source) {
            @match piece {
                Piece::Text(text) => (text_with_timestamps(&text, video, duration)),
                Piece::Break => br;
                Piece::Link { href, text } => (link(&href, &text, video)),
            }
        }
    }
}

/// The plain text of rustypipe HTML (for lengths and cut points).
pub(crate) fn plain_text(source: &str) -> String {
    let mut text = String::new();
    for piece in pieces(source) {
        match piece {
            Piece::Text(part) => text.push_str(&part),
            Piece::Break => text.push('\n'),
            Piece::Link { text: part, .. } => text.push_str(&part),
        }
    }
    text
}

#[cfg(test)]
#[path = "rich_text_tests.rs"]
mod tests;
