use tokio::io::AsyncReadExt;
use tokio::net::TcpListener;
use tokio::net::TcpStream;

use crate::feed_rss::{RssEntry, RssError, feed_url, fetch_channel_feed, parse_channel_feed};

const TYPICAL_FEED: &str = r#"<?xml version="1.0"?>
<feed xmlns="http://www.w3.org/2005/Atom" xmlns:yt="http://www.youtube.com/xml/schemas/2015">
  <title>Test Channel</title>
  <entry>
    <yt:videoId>dQw4w9WgXcQ</yt:videoId>
    <title>Rick Astley - Never Gonna Give You Up (Official Music Video)</title>
    <published>2024-01-15T10:30:45.123+00:00</published>
  </entry>
  <entry>
    <yt:videoId>jNQXAC9IVRw</yt:videoId>
    <title>Me at the zoo</title>
    <published>2024-02-03T08:00:00.000+00:00</published>
  </entry>
  <entry>
    <yt:videoId>aqz-KE-bpKQ</yt:videoId>
    <title>YouTube Rewind 2017</title>
    <published>2024-02-04T23:59:59.999+00:00</published>
  </entry>
</feed>
"#;

#[test]
fn rss_parse_typical_feed() {
    let entries = parse_channel_feed(TYPICAL_FEED).expect("a typical feed parses");
    let expected = vec![
        RssEntry {
            video_id: "dQw4w9WgXcQ".to_string(),
            title: "Rick Astley - Never Gonna Give You Up (Official Music Video)".to_string(),
            published_ms: 1_705_314_645_123,
        },
        RssEntry {
            video_id: "jNQXAC9IVRw".to_string(),
            title: "Me at the zoo".to_string(),
            published_ms: 1_706_947_200_000,
        },
        RssEntry {
            video_id: "aqz-KE-bpKQ".to_string(),
            title: "YouTube Rewind 2017".to_string(),
            published_ms: 1_707_091_199_999,
        },
    ];
    assert_eq!(entries, expected);
}

#[test]
fn rss_parse_entities_and_unicode_title() {
    let xml = r#"<feed xmlns:yt="http://www.youtube.com/xml/schemas/2015">
  <entry>
    <yt:videoId>abc123</yt:videoId>
    <title>Tom &amp; Jerry: &lt;The&gt; Movie &amp; Katzen &#228;ngst &#252;&#223;e &#1044;&#1086;&#1073;&#1088;&#1099;&#1077;</title>
  </entry>
</feed>"#;
    let entries = parse_channel_feed(xml).expect("an entity feed parses");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].video_id, "abc123");
    assert_eq!(
        entries[0].title,
        "Tom & Jerry: <The> Movie & Katzen \u{00e4}ngst \u{00fc}\u{00df}e \u{0414}\u{043e}\u{0431}\u{0440}\u{044b}\u{0435}"
    );
    assert_eq!(entries[0].published_ms, 0);
}

#[test]
fn rss_parse_skips_entries_without_valid_id() {
    let xml = format!(
        r#"<feed xmlns:yt="http://www.youtube.com/xml/schemas/2015">
  <entry><yt:videoId>good_one</yt:videoId><title>kept</title></entry>
  <entry><title>no id at all</title></entry>
  <entry><yt:videoId>   </yt:videoId><title>whitespace id</title></entry>
  <entry><yt:videoId>has a space</yt:videoId><title>space id</title></entry>
  <entry><yt:videoId>a/b</yt:videoId><title>slash id</title></entry>
  <entry><yt:videoId>{}</yt:videoId><title>sixty five chars</title></entry>
  <entry><yt:videoId>good_two</yt:videoId><title>kept too</title></entry>
</feed>"#,
        "a".repeat(65)
    );
    let entries = parse_channel_feed(&xml).expect("a mixed feed parses");
    let ids: Vec<&str> = entries.iter().map(|e| e.video_id.as_str()).collect();
    assert_eq!(ids, vec!["good_one", "good_two"]);
}

#[test]
fn rss_parse_duplicate_ids_keep_first() {
    let xml = r#"<feed xmlns:yt="http://www.youtube.com/xml/schemas/2015">
  <entry><yt:videoId>dup01</yt:videoId><title>first</title></entry>
  <entry><yt:videoId>dup01</yt:videoId><title>second</title></entry>
  <entry><yt:videoId>uniq</yt:videoId><title>other</title></entry>
</feed>"#;
    let entries = parse_channel_feed(xml).expect("a duplicate feed parses");
    let ids: Vec<&str> = entries.iter().map(|e| e.video_id.as_str()).collect();
    assert_eq!(ids, vec!["dup01", "uniq"]);
    assert_eq!(entries[0].title, "first");
}

#[test]
fn rss_parse_bad_or_missing_published_is_zero() {
    let xml = r#"<feed xmlns:yt="http://www.youtube.com/xml/schemas/2015">
  <entry><yt:videoId>no_date</yt:videoId></entry>
  <entry><yt:videoId>bad_date</yt:videoId><published>not a date at all</published></entry>
</feed>"#;
    let entries = parse_channel_feed(xml).expect("a dateless feed parses");
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].published_ms, 0);
    assert_eq!(entries[1].published_ms, 0);
}

#[test]
fn rss_parse_empty_feed_is_ok_empty() {
    let xml = r#"<feed xmlns="http://www.w3.org/2005/Atom"><title>Empty</title></feed>"#;
    let entries = parse_channel_feed(xml).expect("an empty feed parses");
    assert!(entries.is_empty());
}

#[test]
fn rss_parse_malformed_is_error() {
    let truncated = r#"<feed xmlns:yt="http://www.youtube.com/xml/schemas/2015">
  <entry><yt:videoId>abc
"#;
    assert_eq!(parse_channel_feed(truncated), Err(RssError::Malformed));
    assert_eq!(
        parse_channel_feed("this is not xml"),
        Err(RssError::Malformed)
    );
    assert_eq!(parse_channel_feed(""), Err(RssError::Malformed));
}

#[test]
fn rss_parse_caps_at_100_entries() {
    let mut xml = String::from("<feed xmlns:yt=\"http://www.youtube.com/xml/schemas/2015\">");
    for i in 0..150 {
        xml.push_str(&format!(
            "<entry><yt:videoId>vid{i:03}</yt:videoId><title>{i}</title></entry>"
        ));
    }
    xml.push_str("</feed>");
    let entries = parse_channel_feed(&xml).expect("a big feed parses");
    assert_eq!(entries.len(), 100);
    assert_eq!(entries[0].video_id, "vid000");
    assert_eq!(entries[99].video_id, "vid099");
}

#[test]
fn rss_parse_negative_and_far_future_dates_do_not_panic() {
    let xml = r#"<feed xmlns:yt="http://www.youtube.com/xml/schemas/2015">
  <entry><yt:videoId>ancient</yt:videoId><published>0001-01-01T00:00:00.000+00:00</published></entry>
  <entry><yt:videoId>future</yt:videoId><published>9999-12-31T23:59:59.999+00:00</published></entry>
</feed>"#;
    let entries = parse_channel_feed(xml).expect("an extreme feed parses");
    assert_eq!(entries.len(), 2);
    let ancient = entries[0].published_ms;
    let future = entries[1].published_ms;
    assert!(ancient <= 0, "year 0001 must give a value or 0");
    assert!(future > 0, "year 9999 must give a positive value");
}

#[test]
fn rss_feed_url_accepts_ids_and_rejects_injection() {
    assert_eq!(
        feed_url("http://127.0.0.1:1/base", "abc-123_X"),
        Some("http://127.0.0.1:1/base?channel_id=abc-123_X".to_string())
    );
    assert_eq!(feed_url("http://127.0.0.1:1/base", "a&b=c"), None);
    assert_eq!(feed_url("http://127.0.0.1:1/base", "a b"), None);
    assert_eq!(feed_url("http://127.0.0.1:1/base", ""), None);
    assert_eq!(feed_url("http://127.0.0.1:1/base", &"a".repeat(65)), None);
    assert_eq!(feed_url("http://127.0.0.1:1/base", "../x"), None);
}

async fn read_one_request(stream: &mut TcpStream) -> String {
    let mut buffer = vec![0_u8; 4096];
    let mut request = String::new();
    loop {
        let count = stream
            .read(&mut buffer)
            .await
            .expect("a read from the test client");
        if count == 0 {
            break;
        }
        request.push_str(&String::from_utf8_lossy(&buffer[..count]));
        if request.contains("\r\n\r\n") {
            break;
        }
    }
    request
}

async fn serve_raw_response(listener: TcpListener, response: String) -> String {
    let (stream, _addr) = listener.accept().await.expect("a test client connects");
    let mut stream = stream;
    let request = read_one_request(&mut stream).await;
    tokio::io::AsyncWriteExt::write_all(&mut stream, response.as_bytes())
        .await
        .expect("the test server writes");
    request
}

async fn serve_body(listener: TcpListener, body: String) -> String {
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    serve_raw_response(listener, response).await
}

fn http_error_response(status: u16, reason: &str) -> String {
    format!("HTTP/1.1 {status} {reason}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
}

async fn bind_listener() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("the test server binds");
    let addr = listener
        .local_addr()
        .expect("the bound server has an address");
    (listener, format!("http://{addr}"))
}

#[tokio::test]
async fn rss_fetch_ok_returns_entries() {
    let body = r#"<feed xmlns:yt="http://www.youtube.com/xml/schemas/2015">
  <entry>
    <yt:videoId>ok01</yt:videoId>
    <title>Fetched</title>
    <published>2024-01-15T10:30:45.123+00:00</published>
  </entry>
</feed>"#;
    let (listener, base) = bind_listener().await;
    let task = tokio::spawn(serve_body(listener, body.to_string()));
    let entries = fetch_channel_feed(&reqwest::Client::new(), &base, "UCtest")
        .await
        .expect("the fetch succeeds");
    let request = task.await.expect("the server task ends");
    assert!(
        request.starts_with("GET /?channel_id=UCtest HTTP/1.1"),
        "the request path is not channel-scoped: {request}"
    );
    assert_eq!(
        entries,
        vec![RssEntry {
            video_id: "ok01".to_string(),
            title: "Fetched".to_string(),
            published_ms: 1_705_314_645_123,
        }]
    );
}

#[tokio::test]
async fn rss_fetch_404_is_http_error() {
    let (listener, base) = bind_listener().await;
    let task = tokio::spawn(serve_raw_response(
        listener,
        http_error_response(404, "Not Found"),
    ));
    let error = fetch_channel_feed(&reqwest::Client::new(), &base, "UCtest")
        .await
        .expect_err("a 404 is an error");
    let _ = task.await;
    assert_eq!(error, RssError::Http(404));
}

#[tokio::test]
async fn rss_fetch_oversize_body_is_too_large() {
    let body = "a".repeat(crate::feed_rss::RSS_MAX_BYTES + 1);
    let (listener, base) = bind_listener().await;
    let task = tokio::spawn(serve_body(listener, body));
    let error = fetch_channel_feed(&reqwest::Client::new(), &base, "UCtest")
        .await
        .expect_err("an oversize body is an error");
    let _ = task.await;
    assert_eq!(error, RssError::TooLarge);
}

#[tokio::test]
async fn rss_fetch_connection_refused_is_network() {
    let (listener, base) = bind_listener().await;
    drop(listener);
    let error = fetch_channel_feed(&reqwest::Client::new(), &base, "UCtest")
        .await
        .expect_err("a refused connection is an error");
    assert_eq!(error, RssError::Network);
}
