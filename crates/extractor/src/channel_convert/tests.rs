use super::*;

fn fixture_channel(
    has_shorts: bool,
    has_live: bool,
    subscriber_count: Option<u64>,
) -> RustyChannel<Paginator<VideoItem>> {
    serde_json::from_value(serde_json::json!({
        "id": "UCtest",
        "name": "Test Channel",
        "handle": "@testhandle",
        "subscriber_count": subscriber_count,
        "video_count": 42,
        "avatar": [
            { "url": "https://example.com/av-small.jpg", "width": 80, "height": 80 },
            { "url": "https://example.com/av-large.jpg", "width": 480, "height": 480 }
        ],
        "verification": "verified",
        "description": "A test channel description",
        "tags": ["test"],
        "banner": [
            { "url": "https://example.com/banner.jpg", "width": 1128, "height": 752 }
        ],
        "has_shorts": has_shorts,
        "has_live": has_live,
        "visitor_data": "channel-vd",
        "content": {
            "count": 20,
            "items": [
                {
                    "id": "vid01",
                    "name": "First video",
                    "duration": 60,
                    "thumbnail": [
                        { "url": "https://example.com/v1.jpg", "width": 120, "height": 90 }
                    ],
                    "channel": null,
                    "publish_date": "2026-10-01T00:00:00Z",
                    "publish_date_txt": "1 day ago",
                    "view_count": 100,
                    "is_live": false,
                    "is_short": false,
                    "is_upcoming": false,
                    "short_description": "Video text"
                }
            ],
            "ctoken": "channel-ctoken",
            "visitor_data": null,
            "endpoint": "browse",
            "authenticated": false
        }
    }))
    .expect("valid channel JSON")
}

#[test]
fn converts_channel_fields() {
    let result = fixture_channel(true, false, Some(1234));
    let page = channel(&result);
    assert_eq!(page.id.as_deref(), Some("UCtest"));
    assert_eq!(page.name.as_deref(), Some("Test Channel"));
    assert_eq!(
        page.avatar_url.as_deref(),
        Some("https://example.com/av-large.jpg"),
        "the largest avatar wins"
    );
    assert_eq!(
        page.banner_url.as_deref(),
        Some("https://example.com/banner.jpg")
    );
    assert_eq!(
        page.description.as_deref(),
        Some("A test channel description")
    );
    assert_eq!(page.subscriber_count, 1234);
    assert!(page.verified, "channel is verified");
    assert!(
        page.nextpage.is_some(),
        "next page encoded when a ctoken is present"
    );
}

#[test]
fn unknown_subscriber_count_is_minus_one() {
    let result = fixture_channel(false, false, None);
    let page = channel(&result);
    assert_eq!(page.subscriber_count, -1, "hidden subscribers map to -1");
}

#[test]
fn item_without_channel_gets_channel_uploader() {
    let result = fixture_channel(false, false, Some(1234));
    let page = channel(&result);
    assert_eq!(page.related_streams.len(), 1, "one item converted");
    let ContentItem::Stream(stream) = &page.related_streams[0] else {
        panic!("expected a stream item");
    };
    assert_eq!(stream.url.as_deref(), Some("/watch?v=vid01"));
    assert_eq!(
        stream.uploader_name.as_deref(),
        Some("Test Channel"),
        "uploader name falls back to the channel name"
    );
    assert_eq!(
        stream.uploader_url.as_deref(),
        Some("/channel/UCtest"),
        "uploader url falls back to the channel url"
    );
    assert_eq!(
        stream.uploader_avatar.as_deref(),
        Some("https://example.com/av-large.jpg"),
        "uploader avatar falls back to the channel avatar"
    );
}

#[test]
fn tabs_follow_channel_flags() {
    let both = channel(&fixture_channel(true, true, Some(1)));
    let names: Vec<&str> = both.tabs.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(
        names,
        vec!["shorts", "livestreams", "playlists"],
        "all tabs present when the channel has shorts and live"
    );
    let none = channel(&fixture_channel(false, false, Some(1)));
    let names: Vec<&str> = none.tabs.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, vec!["playlists"], "only the playlists tab remains");
}

#[test]
fn tab_data_round_trips() {
    for tab in ["shorts", "livestreams", "playlists"] {
        let token = encode_tab_data("UCtest", tab);
        let decoded = decode_tab_data(&token).expect("token round-trips");
        assert_eq!(decoded.channel_id, "UCtest");
        assert_eq!(decoded.tab, tab);
    }
    let page = channel(&fixture_channel(true, false, Some(1)));
    let tab = page
        .tabs
        .iter()
        .find(|t| t.name == "playlists")
        .expect("playlists tab present");
    let decoded = decode_tab_data(&tab.data).expect("tab data decodes");
    assert_eq!(decoded.channel_id, "UCtest");
    assert_eq!(decoded.tab, "playlists");
}

#[test]
fn decode_tab_data_rejects_garbage() {
    assert!(
        matches!(
            decode_tab_data("not a token"),
            Err(ExtractError::BadTabData)
        ),
        "garbage decodes to BadTabData"
    );
}

#[test]
fn channel_page_maps_items_and_nextpage() {
    let result = fixture_channel(false, false, Some(1));
    let page = channel_page(&result.content, result.visitor_data.as_deref());
    assert_eq!(page.related_streams.len(), 1, "one item converted");
    let ContentItem::Stream(stream) = &page.related_streams[0] else {
        panic!("expected a stream item");
    };
    assert_eq!(stream.url.as_deref(), Some("/watch?v=vid01"));
    assert!(
        page.nextpage.is_some(),
        "next page encoded when a ctoken is present"
    );
}

/// The upstream (NewPipe `ListLinkHandler`) tab handler for the livestreams
/// tab, exactly as `reference/Piped-Backend` serialises it into
/// `tabs[].data` and the Piped frontend sends it back.
const UPSTREAM_HANDLER_JSON: &str = concat!(
    r#"{"originalUrl":"https://www.youtube.com/channel/UCuAXFkgsw1L7xaCfnd5JJOw/streams","#,
    r#""url":"https://www.youtube.com/channel/UCuAXFkgsw1L7xaCfnd5JJOw/streams","#,
    r#""id":"UCuAXFkgsw1L7xaCfnd5JJOw","#,
    r#""contentFilters":["livestreams"],"sortFilter":""}"#
);

/// [`UPSTREAM_HANDLER_JSON`] base64-encoded, the form upstream clients that
/// pass the handler through unchanged send.
const UPSTREAM_HANDLER_BASE64: &str = concat!(
    "eyJvcmlnaW5hbFVybCI6Imh0dHBzOi8vd3d3LnlvdXR1YmUuY29tL2NoYW5",
    "uZWwvVUN1QVhGa2dzdzFMN3hhQ2ZuZDVKSk93L3N0cmVhbXMiLCJ1cmwiOi",
    "JodHRwczovL3d3dy55b3V0dWJlLmNvbS9jaGFubmVsL1VDdUFYRmtnc3cxT",
    "Dd4YUNmbmQ1SkpPdy9zdHJlYW1zIiwiaWQiOiJVQ3VBWEZrZ3N3MUw3eGFD",
    "Zm5kNUpKT3ciLCJjb250ZW50RmlsdGVycyI6WyJsaXZlc3RyZWFtcyJdLCJ",
    "zb3J0RmlsdGVyIjoiIn0="
);

/// The upstream pair array `[["live","UC…"]]`, base64-encoded.
const UPSTREAM_PAIRS_BASE64: &str = "W1sibGl2ZSIsIlVDdUFYRmtnc3cxTDd4YUNmbmQ1SkpPdyJdXQ==";

/// A channel id long enough to pass validation.
const CHANNEL_ID: &str = "UCuAXFkgsw1L7xaCfnd5JJOw";

#[test]
fn decode_tab_data_accepts_the_upstream_handler_json() {
    let decoded = decode_tab_data(UPSTREAM_HANDLER_JSON).expect("upstream handler JSON decodes");
    assert_eq!(decoded.channel_id, CHANNEL_ID, "the id field is used");
    assert_eq!(decoded.tab, "livestreams", "contentFilters names the tab");
    let snake_case =
        decode_tab_data(r#"{"id":"UCuAXFkgsw1L7xaCfnd5JJOw","content_filters":["shorts"]}"#)
            .expect("the snake_case field name decodes too");
    assert_eq!(snake_case.tab, "shorts", "shorts is served as shorts");
    let from_url = decode_tab_data(
        r#"{"url":"https://www.youtube.com/channel/UCuAXFkgsw1L7xaCfnd5JJOw/playlists","contentFilters":["playlists"]}"#,
    )
    .expect("the channel id in the URL is used when id is absent");
    assert_eq!(from_url.channel_id, CHANNEL_ID, "id taken from the URL");
    assert_eq!(
        from_url.tab, "playlists",
        "playlists is served as playlists"
    );
}

#[test]
fn decode_tab_data_accepts_both_base64_upstream_forms() {
    let handler = decode_tab_data(UPSTREAM_HANDLER_BASE64).expect("base64 handler JSON decodes");
    assert_eq!(handler.channel_id, CHANNEL_ID, "same id as the plain JSON");
    assert_eq!(handler.tab, "livestreams", "same tab as the plain JSON");
    let pairs = decode_tab_data(UPSTREAM_PAIRS_BASE64).expect("base64 pair array decodes");
    assert_eq!(
        pairs.channel_id, CHANNEL_ID,
        "the UC… element is the channel id"
    );
    assert_eq!(pairs.tab, "livestreams", "`live` maps to livestreams");
}

#[test]
fn decode_tab_data_rejects_upstream_tabs_we_do_not_serve() {
    for (data, why) in [
        (
            r#"{"id":"UCuAXFkgsw1L7xaCfnd5JJOw","contentFilters":["videos"]}"#,
            "the videos tab is the channel page itself",
        ),
        (
            r#"{"id":"UCuAXFkgsw1L7xaCfnd5JJOw","contentFilters":[]}"#,
            "no content filter means no tab",
        ),
        (
            r#"{"url":"https://www.youtube.com/@somehandle","contentFilters":["shorts"]}"#,
            "a handle is not a channel id",
        ),
        ("[]", "an empty pair array carries nothing"),
    ] {
        assert!(
            matches!(decode_tab_data(data), Err(ExtractError::BadTabData)),
            "{data} rejected: {why}"
        );
    }
}
