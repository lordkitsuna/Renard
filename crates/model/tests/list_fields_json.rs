//! Contract test for the plain list fields of the API types: a missing key
//! and a `null` both deserialize to an empty list, a real list still parses,
//! and the serialized JSON stays byte-identical to the pre-6.4 output.

use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::playlist::Playlist;
use model::search::SearchResult;
use model::streams::{MetaInfo, PreviewFrames, Streams};

/// One row of a list-field table: the JSON to parse and the number of list
/// entries expected to remain.
struct Case<'a> {
    /// What the row varies (missing key, `null`, real list).
    name: &'a str,
    /// The JSON object to parse.
    json: &'a str,
    /// Entries expected in each list field after parsing.
    expect: usize,
}

/// The three rows every list-field test table carries.
fn rows<'a>(missing: &'a str, null: &'a str, list: &'a str) -> [Case<'a>; 3] {
    [
        Case {
            name: "missing key",
            json: missing,
            expect: 0,
        },
        Case {
            name: "null",
            json: null,
            expect: 0,
        },
        Case {
            name: "real list",
            json: list,
            expect: 1,
        },
    ]
}

/// A stream search/related item that parses as a `ContentItem::Stream`
/// (its non-Option fields carry their "unknown" values).
const STREAM_ITEM: &str = r#"{"type":"stream","duration":-1,"views":-1,"uploaded":-1,"uploaderVerified":false,"isShort":false}"#;

/// The required non-list fields of `PreviewFrames`, without braces.
const PREVIEW_FIELDS: &str = r#""frameWidth":0,"frameHeight":0,"totalCount":0,"durationPerFrame":0,"framesPerPageX":0,"framesPerPageY":0"#;

#[test]
fn playlist_list_fields_accept_missing_and_null() {
    let list = r#"{"videos":1,"relatedStreams":[{"type":"stream","duration":-1,"views":-1,"uploaded":-1,"uploaderVerified":false,"isShort":false}]}"#;
    for case in rows(
        r#"{"videos":1}"#,
        r#"{"videos":1,"relatedStreams":null}"#,
        list,
    ) {
        let playlist: Playlist = serde_json::from_str(case.json)
            .unwrap_or_else(|error| panic!("{}: {error}", case.name));
        assert_eq!(playlist.related_streams.len(), case.expect, "{}", case.name);
    }
}

#[test]
fn channel_list_fields_accept_missing_and_null() {
    let tab = r#"{"name":"shorts","data":"x"}"#;
    let base = r#""subscriberCount":0,"verified":false,"#;
    let list = format!(r#"{{{base}"relatedStreams":[{STREAM_ITEM}],"tabs":[{tab}]}}"#);
    let missing = r#"{"subscriberCount":0,"verified":false}"#;
    let null = format!(r#"{{{base}"relatedStreams":null,"tabs":null}}"#);
    for case in rows(missing, &null, &list) {
        let channel: Channel = serde_json::from_str(case.json)
            .unwrap_or_else(|error| panic!("{}: {error}", case.name));
        assert_eq!(channel.related_streams.len(), case.expect, "{}", case.name);
        assert_eq!(channel.tabs.len(), case.expect, "{}", case.name);
    }
}

#[test]
fn streams_page_list_fields_accept_missing_and_null() {
    let list = format!(r#"{{"relatedStreams":[{STREAM_ITEM}]}}"#);
    for case in rows(r#"{}"#, r#"{"relatedStreams":null}"#, &list) {
        let page: StreamsPage = serde_json::from_str(case.json)
            .unwrap_or_else(|error| panic!("{}: {error}", case.name));
        assert_eq!(page.related_streams.len(), case.expect, "{}", case.name);
    }
}

#[test]
fn channel_tab_page_list_fields_accept_missing_and_null() {
    let list = format!(r#"{{"content":[{STREAM_ITEM}]}}"#);
    for case in rows(r#"{}"#, r#"{"content":null}"#, &list) {
        let page: ChannelTabPage = serde_json::from_str(case.json)
            .unwrap_or_else(|error| panic!("{}: {error}", case.name));
        assert_eq!(page.content.len(), case.expect, "{}", case.name);
    }
}

#[test]
fn comments_page_list_fields_accept_missing_and_null() {
    let comment = r#"{"author":"a","thumbnail":"t","commentId":"c","commentedTime":"now","commentorUrl":"/channel/UCx","likeCount":1,"replyCount":1,"hearted":true,"pinned":false,"verified":false,"creatorReplied":false,"channelOwner":false}"#;
    let base = r#""disabled":false,"commentCount":0,"#;
    let list = format!(r#"{{{base}"comments":[{comment}]}}"#);
    let missing = r#"{"disabled":false,"commentCount":0}"#;
    let null = format!(r#"{{{base}"comments":null}}"#);
    for case in rows(missing, &null, &list) {
        let page: CommentsPage = serde_json::from_str(case.json)
            .unwrap_or_else(|error| panic!("{}: {error}", case.name));
        assert_eq!(page.comments.len(), case.expect, "{}", case.name);
    }
}

#[test]
fn search_result_list_fields_accept_missing_and_null() {
    let base = r#""corrected":false,"#;
    let list = format!(r#"{{{base}"items":[{STREAM_ITEM}]}}"#);
    let null = format!(r#"{{{base}"items":null}}"#);
    for case in rows(r#"{"corrected":false}"#, &null, &list) {
        let result: SearchResult = serde_json::from_str(case.json)
            .unwrap_or_else(|error| panic!("{}: {error}", case.name));
        assert_eq!(result.items.len(), case.expect, "{}", case.name);
    }
}

/// Entry counts of the eight list fields of `Streams`, in field order.
fn streams_list_counts(streams: &Streams) -> Vec<usize> {
    vec![
        streams.tags.len(),
        streams.meta_info.len(),
        streams.audio_streams.len(),
        streams.video_streams.len(),
        streams.related_streams.len(),
        streams.subtitles.len(),
        streams.chapters.len(),
        streams.preview_frames.len(),
    ]
}

#[test]
fn streams_list_fields_accept_missing_and_null() {
    let base = r#""uploaderVerified":false,"duration":0,"views":0,"likes":0,"dislikes":0,"uploaderSubscriberCount":0,"uploaded":0,"livestream":false,"#;
    let piped = r#"{"videoOnly":false,"itag":1,"bitrate":-1,"initStart":-1,"initEnd":-1,"indexStart":-1,"indexEnd":-1,"width":0,"height":0,"fps":0,"contentLength":-1}"#;
    let list = format!(
        r#"{{{base}"tags":["a"],"metaInfo":[{{}}],"audioStreams":[{piped}],"videoStreams":[{piped}],"relatedStreams":[{STREAM_ITEM}],"subtitles":[{{"autoGenerated":false}}],"chapters":[{{"start":0}}],"previewFrames":[{{{PREVIEW_FIELDS}}}]}}"#
    );
    let missing = r#"{"uploaderVerified":false,"duration":0,"views":0,"likes":0,"dislikes":0,"uploaderSubscriberCount":0,"uploaded":0,"livestream":false}"#;
    let null = format!(
        r#"{{{base}"tags":null,"metaInfo":null,"audioStreams":null,"videoStreams":null,"relatedStreams":null,"subtitles":null,"chapters":null,"previewFrames":null}}"#
    );
    for case in rows(missing, &null, &list) {
        let streams: Streams = serde_json::from_str(case.json)
            .unwrap_or_else(|error| panic!("{}: {error}", case.name));
        assert_eq!(
            streams_list_counts(&streams),
            vec![case.expect; 8],
            "{}",
            case.name
        );
    }
}

#[test]
fn preview_frames_list_fields_accept_missing_and_null() {
    let list = format!(r#"{{{PREVIEW_FIELDS},"urls":["a"]}}"#);
    let missing = format!(r#"{{{PREVIEW_FIELDS}}}"#);
    let null = format!(r#"{{{PREVIEW_FIELDS},"urls":null}}"#);
    for case in rows(&missing, &null, &list) {
        let frames: PreviewFrames = serde_json::from_str(case.json)
            .unwrap_or_else(|error| panic!("{}: {error}", case.name));
        assert_eq!(frames.urls.len(), case.expect, "{}", case.name);
    }
}

#[test]
fn meta_info_list_fields_accept_missing_and_null() {
    let list = r#"{"urls":["a"],"urlTexts":["b"]}"#;
    for case in rows(r#"{}"#, r#"{"urls":null,"urlTexts":null}"#, list) {
        let info: MetaInfo = serde_json::from_str(case.json)
            .unwrap_or_else(|error| panic!("{}: {error}", case.name));
        assert_eq!(info.urls.len(), case.expect, "{}", case.name);
        assert_eq!(info.url_texts.len(), case.expect, "{}", case.name);
    }
}

/// The serialized JSON of the playlist types is byte-identical to the
/// pre-6.4 output (captured before the `deserialize_with` attributes).
#[test]
fn playlist_serialization_unchanged() {
    let expected = r#"{"name":null,"thumbnailUrl":null,"description":null,"bannerUrl":null,"nextpage":null,"uploader":null,"uploaderUrl":null,"uploaderAvatar":null,"videos":0,"relatedStreams":[]}"#;
    assert_eq!(
        serde_json::to_string(&Playlist::default()).expect("serializes"),
        expected
    );
}

/// The serialized JSON of the channel types is byte-identical to the
/// pre-6.4 output (captured before the `deserialize_with` attributes).
#[test]
fn channel_serialization_unchanged() {
    let expected_channel = r#"{"id":null,"name":null,"avatarUrl":null,"bannerUrl":null,"description":null,"nextpage":null,"subscriberCount":0,"verified":false,"relatedStreams":[],"tabs":[]}"#;
    let expected_streams_page = r#"{"nextpage":null,"relatedStreams":[]}"#;
    let expected_tab_page = r#"{"nextpage":null,"content":[]}"#;
    assert_eq!(
        serde_json::to_string(&Channel::default()).expect("serializes"),
        expected_channel
    );
    assert_eq!(
        serde_json::to_string(&StreamsPage::default()).expect("serializes"),
        expected_streams_page
    );
    assert_eq!(
        serde_json::to_string(&ChannelTabPage::default()).expect("serializes"),
        expected_tab_page
    );
}

/// The serialized JSON of the comment types is byte-identical to the
/// pre-6.4 output (captured before the `deserialize_with` attributes).
#[test]
fn comments_serialization_unchanged() {
    let expected = r#"{"comments":[],"nextpage":null,"disabled":false,"commentCount":0}"#;
    assert_eq!(
        serde_json::to_string(&CommentsPage::default()).expect("serializes"),
        expected
    );
}

/// The serialized JSON of the search types is byte-identical to the
/// pre-6.4 output (captured before the `deserialize_with` attributes).
#[test]
fn search_serialization_unchanged() {
    let expected = r#"{"items":[],"nextpage":null,"suggestion":null,"corrected":false}"#;
    assert_eq!(
        serde_json::to_string(&SearchResult::default()).expect("serializes"),
        expected
    );
}

/// The serialized JSON of the stream types is byte-identical to the
/// pre-6.4 output (captured before the `deserialize_with` attributes).
#[test]
fn streams_serialization_unchanged() {
    let expected_streams = r#"{"title":null,"description":null,"uploadDate":null,"uploader":null,"uploaderUrl":null,"uploaderAvatar":null,"thumbnailUrl":null,"hls":null,"dash":null,"lbryId":null,"category":null,"license":null,"visibility":null,"tags":[],"metaInfo":[],"uploaderVerified":false,"duration":0,"views":0,"likes":0,"dislikes":0,"uploaderSubscriberCount":0,"uploaded":0,"audioStreams":[],"videoStreams":[],"relatedStreams":[],"subtitles":[],"livestream":false,"proxyUrl":null,"chapters":[],"previewFrames":[],"serverAbrStreamingUrl":null,"videoPlaybackUstreamerConfig":null}"#;
    let expected_meta_info = r#"{"title":null,"description":null,"urls":[],"urlTexts":[]}"#;
    let expected_preview_frames = r#"{"urls":[],"frameWidth":0,"frameHeight":0,"totalCount":0,"durationPerFrame":0,"framesPerPageX":0,"framesPerPageY":0}"#;
    assert_eq!(
        serde_json::to_string(&Streams::default()).expect("serializes"),
        expected_streams
    );
    assert_eq!(
        serde_json::to_string(&MetaInfo::default()).expect("serializes"),
        expected_meta_info
    );
    assert_eq!(
        serde_json::to_string(&PreviewFrames::default()).expect("serializes"),
        expected_preview_frames
    );
}
