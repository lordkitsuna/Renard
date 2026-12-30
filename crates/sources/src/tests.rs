//! Unit tests for the YouTube source against a stub extractor.

use extractor::{ExtractError, Extractor};
use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::music_search::MusicSearchKind;
use model::playlist::Playlist;
use model::search::{ChannelItem, ContentItem, SearchFilter, SearchResult};
use model::streams::{StreamItem, Streams};
use model::video_id::VideoId;

use super::source::Source;
use super::youtube::YouTubeSource;
use crate::error::SourceError;

/// An extractor whose `channel` and `streams` return fixed data.
struct Stub {
    channel: Option<Channel>,
    streams: Option<Streams>,
}

impl Extractor for Stub {
    async fn streams(&self, _video_id: &VideoId) -> Result<Streams, ExtractError> {
        self.streams.clone().ok_or(ExtractError::NotFound)
    }

    async fn comments(&self, _video_id: &VideoId) -> Result<CommentsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn comments_next(
        &self,
        _video_id: &VideoId,
        _nextpage: &str,
    ) -> Result<CommentsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn search(
        &self,
        _query: &str,
        _filter: SearchFilter,
    ) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn search_next(&self, _token: &str) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn music_search(
        &self,
        _query: &str,
        _kind: MusicSearchKind,
    ) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn music_search_next(&self, _token: &str) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn suggestions(&self, _query: &str) -> Result<Vec<String>, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel(&self, _id: &str) -> Result<Channel, ExtractError> {
        self.channel.clone().ok_or(ExtractError::NotFound)
    }

    async fn channel_by_name(&self, _name: &str) -> Result<Channel, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_next(&self, _id: &str, _nextpage: &str) -> Result<StreamsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_tab(
        &self,
        _data: &str,
        _nextpage: Option<&str>,
    ) -> Result<ChannelTabPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn playlist(&self, _id: &str) -> Result<Playlist, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn playlist_next(&self, _id: &str, _nextpage: &str) -> Result<StreamsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }
}

/// A related-stream item with the given `url`, `uploaded` and `duration`.
fn stream_item(url: &str, uploaded: i64, duration: i64) -> StreamItem {
    StreamItem {
        url: Some(url.to_owned()),
        title: Some("a video".to_owned()),
        uploader_name: Some("an uploader".to_owned()),
        uploaded,
        duration,
        ..StreamItem::default()
    }
}

/// A channel page whose related streams are the given stream items.
fn channel_page(items: Vec<StreamItem>) -> Channel {
    Channel {
        id: Some("UC123".to_owned()),
        name: Some("a test channel".to_owned()),
        related_streams: items.into_iter().map(ContentItem::Stream).collect(),
        ..Channel::default()
    }
}

fn channel_ref() -> model::source::ChannelRef {
    model::source::ChannelRef {
        service: model::source::Service::YouTube,
        id: "UC123".to_owned(),
        login_or_handle: None,
        name: None,
    }
}

#[tokio::test]
async fn resolve_channel_accepts_id_path_and_url() {
    let source = YouTubeSource::new(Stub {
        channel: None,
        streams: None,
    });
    for input in [
        "UC123",
        "/channel/UC123",
        "https://www.youtube.com/channel/UC123",
        "https://www.youtube.com/channel/UC123/",
    ] {
        let channel = source.resolve_channel(input).await.unwrap();
        assert_eq!(channel.id, "UC123", "input {input}");
        assert_eq!(channel.service, model::source::Service::YouTube);
    }
}

#[tokio::test]
async fn resolve_channel_rejects_handles_and_garbage() {
    let source = YouTubeSource::new(Stub {
        channel: None,
        streams: None,
    });
    for input in ["@handle", "/user/foo", "/channel/", ""] {
        let err = source.resolve_channel(input).await.unwrap_err();
        assert!(matches!(err, SourceError::NotFound), "input {input}");
    }
}

#[tokio::test]
async fn channel_items_maps_a_regular_stream() {
    let source = YouTubeSource::new(Stub {
        channel: Some(channel_page(vec![stream_item(
            "/watch?v=abc123&list=pl",
            1000,
            20,
        )])),
        streams: None,
    });
    let items = source.channel_items(&channel_ref()).await.unwrap();
    assert_eq!(items.len(), 1);
    let item = &items[0];
    assert_eq!(item.id, "abc123");
    assert_eq!(item.kind, model::source::ItemKind::Video);
    assert_eq!(item.service, model::source::Service::YouTube);
    assert_eq!(item.channel_id, "UC123");
    assert_eq!(item.channel_name.as_deref(), Some("an uploader"));
    assert_eq!(item.title.as_deref(), Some("a video"));
    assert_eq!(item.published_ms, Some(1000));
    assert_eq!(item.duration_secs, Some(20));
    assert_eq!(item.live_since_ms, None);
    assert_eq!(item.viewers, None);
}

#[tokio::test]
async fn channel_items_marks_live_and_shorts_and_unknown_fields() {
    let items = vec![
        stream_item("/live/l1", 1000, -1),
        stream_item("/shorts/s1", -1, -1),
    ];
    let source = YouTubeSource::new(Stub {
        channel: Some(channel_page(items)),
        streams: None,
    });
    let mapped = source.channel_items(&channel_ref()).await.unwrap();
    assert_eq!(mapped.len(), 2);
    assert_eq!(mapped[0].id, "l1");
    assert_eq!(mapped[0].kind, model::source::ItemKind::Live);
    assert_eq!(mapped[0].duration_secs, None, "-1 duration is unknown");
    assert_eq!(mapped[1].id, "s1");
    assert_eq!(
        mapped[1].kind,
        model::source::ItemKind::Video,
        "shorts are videos"
    );
    assert_eq!(mapped[1].published_ms, None, "-1 upload is unknown");
}

#[tokio::test]
async fn channel_items_skips_non_stream_items() {
    let mut channel = channel_page(vec![stream_item("/watch?v=abc123", 1000, 20)]);
    channel
        .related_streams
        .push(ContentItem::Channel(ChannelItem {
            url: "/channel/other".to_owned(),
            r#type: "channel".to_owned(),
            ..ChannelItem::default()
        }));
    let source = YouTubeSource::new(Stub {
        channel: Some(channel),
        streams: None,
    });
    let items = source.channel_items(&channel_ref()).await.unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, "abc123");
}

#[tokio::test]
async fn channel_items_maps_extractor_errors() {
    let source = YouTubeSource::new(Stub {
        channel: None,
        streams: None,
    });
    let err = source.channel_items(&channel_ref()).await.unwrap_err();
    assert!(matches!(err, SourceError::NotFound));
}

#[tokio::test]
async fn live_status_is_derived_from_the_channel_items() {
    let source = YouTubeSource::new(Stub {
        channel: Some(channel_page(vec![
            stream_item("/watch?v=abc123", 1000, 20),
            stream_item("/live/l1", 1000, -1),
        ])),
        streams: None,
    });
    let statuses = source.live_status(&[channel_ref()]).await.unwrap();
    assert_eq!(statuses.len(), 1);
    assert_eq!(statuses[0].channel_id, "UC123");
    assert!(statuses[0].live);
    assert_eq!(statuses[0].title.as_deref(), Some("a video"));
    assert_eq!(statuses[0].viewers, None);
    assert_eq!(statuses[0].started_ms, None);
}

#[tokio::test]
async fn live_status_is_false_without_a_live_item() {
    let source = YouTubeSource::new(Stub {
        channel: Some(channel_page(vec![stream_item("/watch?v=abc123", 1000, 20)])),
        streams: None,
    });
    let statuses = source.live_status(&[channel_ref()]).await.unwrap();
    assert_eq!(statuses.len(), 1);
    assert!(!statuses[0].live);
    assert_eq!(statuses[0].title, None);
}

#[tokio::test]
async fn playback_returns_the_dash_path_for_a_vod() {
    let source = YouTubeSource::new(Stub {
        channel: None,
        streams: None, // never fetched for VODs
    });
    let item = model::source::Item {
        id: "abc123".to_owned(),
        kind: model::source::ItemKind::Video,
        ..model::source::Item::default()
    };
    let playback = source.playback(&item).await.unwrap();
    assert_eq!(playback.manifest_url, "/x/dash/abc123.mpd");
    assert!(!playback.is_live);
    assert_eq!(playback.format, model::source::PlaybackFormat::Dash);
}

#[tokio::test]
async fn playback_returns_the_hls_manifest_for_a_live_item() {
    let source = YouTubeSource::new(Stub {
        channel: None,
        streams: Some(Streams {
            hls: Some("/hls/a1234567890.m3u8".to_owned()),
            livestream: true,
            ..Streams::default()
        }),
    });
    let item = model::source::Item {
        id: "a1234567890".to_owned(),
        kind: model::source::ItemKind::Live,
        ..model::source::Item::default()
    };
    let playback = source.playback(&item).await.unwrap();
    assert_eq!(playback.manifest_url, "/hls/a1234567890.m3u8");
    assert!(playback.is_live);
    assert_eq!(playback.format, model::source::PlaybackFormat::Hls);
}

#[tokio::test]
async fn playback_of_a_live_item_without_hls_is_unavailable() {
    let source = YouTubeSource::new(Stub {
        channel: None,
        streams: Some(Streams {
            livestream: true,
            ..Streams::default()
        }),
    });
    let item = model::source::Item {
        id: "a1234567890".to_owned(),
        kind: model::source::ItemKind::Live,
        ..model::source::Item::default()
    };
    let err = source.playback(&item).await.unwrap_err();
    assert!(matches!(err, SourceError::Unavailable { .. }));
}

#[test]
fn extract_error_maps_to_source_error() {
    assert!(matches!(
        SourceError::from(ExtractError::NotFound),
        SourceError::NotFound
    ));
    assert!(matches!(
        SourceError::from(ExtractError::unavailable("private".to_owned())),
        SourceError::Unavailable { .. }
    ));
    assert!(matches!(
        SourceError::from(ExtractError::Throttled),
        SourceError::Throttled
    ));
    assert!(matches!(
        SourceError::from(ExtractError::BadNextPage),
        SourceError::Other(_)
    ));
    assert!(matches!(
        SourceError::from(ExtractError::BadTabData),
        SourceError::Other(_)
    ));
}

#[test]
fn service_is_youtube() {
    let source = YouTubeSource::new(Stub {
        channel: None,
        streams: None,
    });
    assert_eq!(source.service(), model::source::Service::YouTube);
}
