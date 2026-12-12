//! Tests for `feed_refresh`: the pure row conversion runs normally; the
//! channel refresh tests need the test database and a local RSS listener and
//! are marked ignored.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use tokio::io::AsyncReadExt;
use tokio::net::TcpListener;
use tokio::net::TcpStream;

use db::FeedItemRow;
use db::TestDb;
use extractor::ExtractError;
use extractor::Extractor;
use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::music_search::MusicSearchKind;
use model::playlist::Playlist;
use model::search::{ContentItem, SearchFilter, SearchResult};
use model::streams::{StreamItem, Streams};
use model::video_id::VideoId;

use crate::feed_refresh::{
    RefreshError, backfill_channel_meta, check_youtube_live, refresh_channel, to_feed_row,
    youtube_live_round,
};

/// An extractor whose `channel` returns the configured uploads, counting its
/// calls; failing stubs answer `Throttled`. Every other method errors.
pub(crate) struct StubExtractor {
    uploads: HashMap<String, Vec<StreamItem>>,
    failing: bool,
    pub(crate) channel_calls: Arc<AtomicU32>,
    /// The video ids `streams` was asked for (lib-2 background check).
    pub(crate) streams_calls: Arc<std::sync::Mutex<Vec<String>>>,
    /// Each channel's Live tab (lib-6), by channel id.
    pub(crate) live_tab: HashMap<String, Vec<StreamItem>>,
    /// Live tab reads.
    pub(crate) live_tab_calls: Arc<AtomicU32>,
}

impl Extractor for StubExtractor {
    async fn streams(&self, video_id: &VideoId) -> Result<Streams, ExtractError> {
        self.streams_calls
            .lock()
            .expect("the lock is not poisoned")
            .push(video_id.as_str().to_owned());
        Err(ExtractError::NotFound)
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
        Err(ExtractError::BadNextPage)
    }

    async fn music_search(
        &self,
        _query: &str,
        _kind: MusicSearchKind,
    ) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn music_search_next(&self, _token: &str) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::BadNextPage)
    }

    async fn suggestions(&self, _query: &str) -> Result<Vec<String>, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel(&self, id: &str) -> Result<Channel, ExtractError> {
        self.channel_calls.fetch_add(1, Ordering::SeqCst);
        if self.failing {
            return Err(ExtractError::Throttled);
        }
        let items = self.uploads.get(id).cloned().unwrap_or_default();
        let related_streams: Vec<ContentItem> =
            items.into_iter().map(ContentItem::Stream).collect();
        let tabs = if self.live_tab.contains_key(id) {
            vec![model::channel::ChannelTab {
                name: "livestreams".to_owned(),
                data: extractor::encode_tab_data(id, "livestreams"),
            }]
        } else {
            Vec::new()
        };
        Ok(Channel {
            tabs,
            name: Some(format!("{id} name")),
            banner_url: Some(format!("https://yt3.example/{id}-banner")),
            description: Some(format!("about {id}")),
            related_streams,
            ..Default::default()
        })
    }

    async fn channel_by_name(&self, _name: &str) -> Result<Channel, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_next(&self, _id: &str, _nextpage: &str) -> Result<StreamsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_tab(
        &self,
        data: &str,
        _nextpage: Option<&str>,
    ) -> Result<ChannelTabPage, ExtractError> {
        let channel = self
            .live_tab
            .keys()
            .find(|id| extractor::encode_tab_data(id, "livestreams") == data)
            .ok_or(ExtractError::NotFound)?;
        self.live_tab_calls.fetch_add(1, Ordering::SeqCst);
        Ok(ChannelTabPage {
            content: self.live_tab[channel]
                .iter()
                .cloned()
                .map(ContentItem::Stream)
                .collect(),
            ..Default::default()
        })
    }

    async fn playlist(&self, _id: &str) -> Result<Playlist, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn playlist_next(&self, _id: &str, _nextpage: &str) -> Result<StreamsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }
}

pub(crate) fn stub(uploads: &[(&str, Vec<StreamItem>)], failing: bool) -> StubExtractor {
    StubExtractor {
        uploads: uploads
            .iter()
            .map(|(id, items)| (id.to_string(), items.clone()))
            .collect(),
        failing,
        channel_calls: Arc::new(AtomicU32::new(0)),
        streams_calls: Arc::default(),
        live_tab: HashMap::new(),
        live_tab_calls: Arc::new(AtomicU32::new(0)),
    }
}

pub(crate) fn item(url: &str, uploaded: i64) -> StreamItem {
    StreamItem {
        url: Some(url.to_owned()),
        uploaded,
        ..Default::default()
    }
}

/// An Atom feed body with one entry per `id`, all published at the same time.
fn rss_body(ids: &[&str]) -> String {
    let mut body = String::from(r#"<feed xmlns:yt="http://www.youtube.com/xml/schemas/2015">"#);
    for id in ids {
        body.push_str(&format!(
            "<entry><yt:videoId>{id}</yt:videoId><title>t</title>\
             <published>2024-01-15T10:30:45.123+00:00</published></entry>"
        ));
    }
    body.push_str("</feed>");
    body
}

#[test]
fn refresh_row_conversion_sets_uploaded_ms_and_payload() {
    let valid = item("/watch?v=dQw4w9WgXcQ", 1_705_314_645_123);
    let row = to_feed_row(&valid).expect("a valid item converts");
    assert_eq!(row.video_id, "dQw4w9WgXcQ");
    assert_eq!(row.uploaded_ms, 1_705_314_645_123);
    assert_eq!(
        row.payload,
        serde_json::to_value(&valid).expect("the item serializes")
    );
    assert_eq!(row.payload["url"], "/watch?v=dQw4w9WgXcQ");

    let unknown = item("/watch?v=dQw4w9WgXcQ", -1);
    let row = to_feed_row(&unknown).expect("an item without upload time converts");
    assert_eq!(row.uploaded_ms, 0);
}

#[test]
fn refresh_row_conversion_skips_invalid_video_id() {
    let urls = [
        "/watch?v=",
        "/watch?v=tooshort",
        "/watch?v=aaaaaaaaaa!",
        "/about",
        "/watch?v=dQw4w9WgXcQ&extra=1",
    ];
    for url in urls {
        let item = item(url, 0);
        assert!(
            to_feed_row(&item).is_none(),
            "an invalid video id should be skipped: {url}"
        );
    }
    let no_url = StreamItem::default();
    assert!(
        to_feed_row(&no_url).is_none(),
        "an item without a URL should be skipped"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn refresh_channel_rss_no_new_ids_skips_extractor() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let row = FeedItemRow {
        video_id: "dQw4w9WgXcQ".to_string(),
        uploaded_ms: 1,
        payload: serde_json::json!({"url": "/watch?v=dQw4w9WgXcQ"}),
    };
    db.upsert_feed_items("UCtest", &[row])
        .await
        .expect("the seed row stores");

    let (listener, base) = bind_listener().await;
    let task = tokio::spawn(serve_body(listener, rss_body(&["dQw4w9WgXcQ"])));
    let extractor = stub(&[], false);
    let found = refresh_channel(db, &extractor, &reqwest::Client::new(), &base, "UCtest")
        .await
        .expect("the refresh succeeds");
    let _request = task.await.expect("the server task ends");

    assert!(!found, "nothing new is reported");
    assert_eq!(
        extractor.channel_calls.load(Ordering::SeqCst),
        0,
        "the extractor must not be called"
    );
    let stored = db
        .latest_feed_items(&["UCtest".to_string()], 10)
        .await
        .expect("the stored items read");
    assert_eq!(stored.len(), 1, "the store is untouched");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn refresh_channel_new_id_calls_extractor_once_and_stores_items() {
    let test_db = TestDb::new().await;
    let db = test_db.db();

    let (listener, base) = bind_listener().await;
    let task = tokio::spawn(serve_body(listener, rss_body(&["bbbbbbbbbbb"])));
    let uploads = vec![(
        "UCtest",
        vec![
            item("/watch?v=bbbbbbbbbbb", 2000),
            item("/watch?v=ccccccccccc", 1000),
        ],
    )];
    let extractor = stub(&uploads, false);
    let found = refresh_channel(db, &extractor, &reqwest::Client::new(), &base, "UCtest")
        .await
        .expect("the refresh succeeds");
    let _request = task.await.expect("the server task ends");

    assert!(found, "a new video id is reported");
    assert_eq!(extractor.channel_calls.load(Ordering::SeqCst), 1);
    let stored = db
        .latest_feed_items(&["UCtest".to_string()], 10)
        .await
        .expect("the stored items read");
    assert_eq!(stored.len(), 2);
    assert_eq!(stored[0].video_id, "bbbbbbbbbbb", "newest first");
    assert_eq!(stored[0].uploaded_ms, 2000);
    assert_eq!(stored[0].payload["url"], "/watch?v=bbbbbbbbbbb");
    assert_eq!(stored[1].video_id, "ccccccccccc");
    assert_eq!(stored[1].payload["url"], "/watch?v=ccccccccccc");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn refresh_channel_rss_failure_falls_back_to_extractor() {
    let test_db = TestDb::new().await;
    let db = test_db.db();

    let (listener, base) = bind_listener().await;
    let task = tokio::spawn(serve_raw_response(
        listener,
        http_error_response(500, "Internal Server Error"),
    ));
    let uploads = vec![("UCtest", vec![item("/watch?v=ccccccccccc", 1000)])];
    let extractor = stub(&uploads, false);
    let found = refresh_channel(db, &extractor, &reqwest::Client::new(), &base, "UCtest")
        .await
        .expect("the refresh succeeds");
    let _request = task.await.expect("the server task ends");

    assert!(found, "the extractor items are new");
    assert_eq!(extractor.channel_calls.load(Ordering::SeqCst), 1);
    let stored = db
        .latest_feed_items(&["UCtest".to_string()], 10)
        .await
        .expect("the stored items read");
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].video_id, "ccccccccccc");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn refresh_channel_extractor_failure_is_error_and_stores_nothing() {
    let test_db = TestDb::new().await;
    let db = test_db.db();

    let (listener, base) = bind_listener().await;
    let task = tokio::spawn(serve_body(listener, rss_body(&["ccccccccccc"])));
    let extractor = stub(&[], true);
    let error = refresh_channel(db, &extractor, &reqwest::Client::new(), &base, "UCtest")
        .await
        .expect_err("the extractor failure is an error");
    let _request = task.await.expect("the server task ends");

    assert_eq!(error, RefreshError::Extractor);
    assert_eq!(extractor.channel_calls.load(Ordering::SeqCst), 1);
    let stored = db
        .latest_feed_items(&["UCtest".to_string()], 10)
        .await
        .expect("the stored items read");
    assert!(stored.is_empty(), "nothing is stored");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn refresh_channel_identical_second_fetch_is_not_new() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let uploads = vec![(
        "UCtest",
        vec![
            item("/watch?v=bbbbbbbbbbb", 2000),
            item("/watch?v=ccccccccccc", 1000),
        ],
    )];

    let (listener, base) = bind_listener().await;
    let task = tokio::spawn(serve_body(listener, rss_body(&["ddddddddddd"])));
    let extractor = stub(&uploads, false);
    let first = refresh_channel(db, &extractor, &reqwest::Client::new(), &base, "UCtest")
        .await
        .expect("the first refresh succeeds");
    let _request = task.await.expect("the server task ends");
    assert!(first, "the first refresh finds new videos");

    let (listener, base) = bind_listener().await;
    let task = tokio::spawn(serve_body(listener, rss_body(&["ddddddddddd"])));
    let found = refresh_channel(db, &extractor, &reqwest::Client::new(), &base, "UCtest")
        .await
        .expect("the second refresh succeeds");
    let _request = task.await.expect("the server task ends");

    assert!(!found, "the identical second fetch is not new");
    assert_eq!(extractor.channel_calls.load(Ordering::SeqCst), 2);
    let stored = db
        .latest_feed_items(&["UCtest".to_string()], 10)
        .await
        .expect("the stored items read");
    assert_eq!(stored.len(), 2, "still one row per video");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn refresh_channel_empty_extractor_result_stores_nothing() {
    let test_db = TestDb::new().await;
    let db = test_db.db();

    let (listener, base) = bind_listener().await;
    let task = tokio::spawn(serve_body(listener, rss_body(&["ccccccccccc"])));
    let extractor = stub(&[], false);
    let found = refresh_channel(db, &extractor, &reqwest::Client::new(), &base, "UCtest")
        .await
        .expect("the refresh succeeds");
    let _request = task.await.expect("the server task ends");

    assert!(!found, "no extractor video is new");
    assert_eq!(extractor.channel_calls.load(Ordering::SeqCst), 1);
    let stored = db
        .latest_feed_items(&["UCtest".to_string()], 10)
        .await
        .expect("the stored items read");
    assert!(stored.is_empty(), "nothing is stored");
}

// Local HTTP test server helpers, copied from `feed_rss_tests`.

pub(crate) async fn read_one_request(stream: &mut TcpStream) -> String {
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

pub(crate) async fn serve_raw_response(listener: TcpListener, response: String) -> String {
    let (stream, _addr) = listener.accept().await.expect("a test client connects");
    let mut stream = stream;
    let request = read_one_request(&mut stream).await;
    tokio::io::AsyncWriteExt::write_all(&mut stream, response.as_bytes())
        .await
        .expect("the test server writes");
    request
}

#[tokio::test]
#[ignore = "requires test database"]
async fn refresh_channel_stores_the_channel_display_data() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let (listener, base) = bind_listener().await;
    let task = tokio::spawn(serve_body(listener, rss_body(&["bbbbbbbbbbb"])));
    let uploads = vec![("UCtest", vec![item("/watch?v=bbbbbbbbbbb", 2000)])];
    let extractor = stub(&uploads, false);
    refresh_channel(db, &extractor, &reqwest::Client::new(), &base, "UCtest")
        .await
        .expect("the refresh succeeds");
    let _request = task.await.expect("the server task ends");

    let meta = db
        .channel_meta("youtube", &["UCtest".to_string()])
        .await
        .expect("the meta reads");
    let meta = meta.get("UCtest").expect("UCtest has display data");
    assert_eq!(meta.name.as_deref(), Some("UCtest name"));
    assert_eq!(
        meta.banner_url.as_deref(),
        Some("https://yt3.example/UCtest-banner")
    );
    assert_eq!(meta.description.as_deref(), Some("about UCtest"));
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn backfill_fetches_subscribed_channels_without_display_data() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", false)
        .await
        .expect("user created")
        .id;
    for channel in ["UCquiet", "UCknown"] {
        db.subscribe(user, "youtube", channel)
            .await
            .expect("subscribed");
    }
    db.upsert_channel_meta(&db::ChannelMetaRow {
        service: "youtube".to_owned(),
        channel_id: "UCknown".to_owned(),
        name: Some("Known".to_owned()),
        ..Default::default()
    })
    .await
    .expect("stored");
    let uploads = vec![("UCquiet", vec![item("/watch?v=qqqqqqqqqqq", 1000)])];
    let extractor = stub(&uploads, false);

    let stored = backfill_channel_meta(db, &extractor, 10).await;
    assert_eq!(stored, 1, "only the channel without display data");
    assert_eq!(extractor.channel_calls.load(Ordering::SeqCst), 1);
    let meta = db
        .channel_meta("youtube", &["UCquiet".to_string()])
        .await
        .expect("the meta reads");
    assert_eq!(meta["UCquiet"].name.as_deref(), Some("UCquiet name"));
    let items = db
        .latest_feed_items(&["UCquiet".to_string()], 10)
        .await
        .expect("the items read");
    assert_eq!(items.len(), 1, "its uploads come along");
    assert_eq!(
        backfill_channel_meta(db, &extractor, 10).await,
        0,
        "nothing is stale any more"
    );
    test_db.drop_schema().await;
}

fn live_item(id: &str, viewers: i64) -> StreamItem {
    StreamItem {
        url: Some(format!("/watch?v={id}")),
        title: Some(format!("{id} live")),
        views: viewers,
        duration: -1,
        uploaded: -1,
        is_live: true,
        ..Default::default()
    }
}

/// lib-6: an RSS entry the Videos tab lacks makes the refresh read the
/// Live tab; its live stream is stored as live and as a feed row.
#[tokio::test]
#[ignore = "requires test database"]
async fn refresh_channel_discovers_live_streams_through_the_live_tab() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let (listener, base) = bind_listener().await;
    let task = tokio::spawn(serve_body(
        listener,
        rss_body(&["bbbbbbbbbbb", "llllllllll1"]),
    ));
    let uploads = vec![("UCtest", vec![item("/watch?v=bbbbbbbbbbb", 2000)])];
    let mut extractor = stub(&uploads, false);
    extractor.live_tab.insert(
        "UCtest".to_string(),
        vec![
            live_item("llllllllll1", 77),
            item("/watch?v=pastpast111", 1500),
            StreamItem {
                url: Some("/watch?v=upcoming111".to_owned()),
                uploaded: -1,
                ..Default::default()
            },
        ],
    );
    refresh_channel(db, &extractor, &reqwest::Client::new(), &base, "UCtest")
        .await
        .expect("the refresh succeeds");
    let _request = task.await.expect("the server task ends");

    assert_eq!(extractor.live_tab_calls.load(Ordering::SeqCst), 1);
    let live = db
        .youtube_live_by_video(&["llllllllll1".to_string()])
        .await
        .expect("read");
    assert_eq!(live["llllllllll1"].viewers, Some(77));
    let stored = db
        .list_feed_video_ids("UCtest")
        .await
        .expect("the stored ids read");
    for id in ["bbbbbbbbbbb", "llllllllll1", "pastpast111"] {
        assert!(
            stored.iter().any(|stored| stored == id),
            "{id} is stored: {stored:?}"
        );
    }
    assert!(
        !stored.iter().any(|stored| stored == "upcoming111"),
        "an undated upcoming stream is left to RSS and the Videos tab"
    );
    test_db.drop_schema().await;
}

/// lib-6: the live-check round reads only watched channels and records a
/// stream's end; the ended stream keeps its first-seen start as its date.
#[tokio::test]
#[ignore = "requires test database"]
async fn the_live_round_follows_a_stream_to_its_end() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let mut extractor = stub(&[], false);
    extractor
        .live_tab
        .insert("UClive".to_string(), vec![live_item("llllllllll2", 5)]);
    extractor.live_tab.insert("UCquiet".to_string(), Vec::new());

    assert_eq!(
        check_youtube_live(db, &extractor, "UClive").await.ok(),
        Some(1)
    );
    assert_eq!(
        youtube_live_round(db, &extractor).await,
        1,
        "only the live channel is watched"
    );
    let started = db
        .youtube_live_by_video(&["llllllllll2".to_string()])
        .await
        .expect("read")["llllllllll2"]
        .started_ms;

    let mut ended = item("/watch?v=llllllllll2", started + 3_600_000);
    ended.title = Some("llllllllll2 recording".to_owned());
    extractor.live_tab.insert("UClive".to_string(), vec![ended]);
    youtube_live_round(db, &extractor).await;
    assert!(
        db.youtube_live_by_video(&["llllllllll2".to_string()])
            .await
            .expect("read")
            .is_empty(),
        "the stream ended"
    );
    assert_eq!(
        youtube_live_round(db, &extractor).await,
        0,
        "nothing is watched any more"
    );
    let rows = db
        .latest_feed_items(&["UClive".to_string()], 10)
        .await
        .expect("read");
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0].uploaded_ms,
        started + 3_600_000,
        "dated by the recording"
    );
    assert_eq!(
        check_youtube_live(db, &extractor, "UCnone").await,
        Err(RefreshError::NotFound),
        "a channel without a Live tab"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn refresh_channel_records_members_only_badges() {
    let test_db = TestDb::new().await;
    let db = test_db.db();

    let (listener, base) = bind_listener().await;
    let task = tokio::spawn(serve_body(listener, rss_body(&["bbbbbbbbbbb"])));
    let mut members = item("/watch?v=bbbbbbbbbbb", 2000);
    members.access = model::streams::ItemAccess::MembersOnly;
    let uploads = vec![("UCtest", vec![members, item("/watch?v=ccccccccccc", 1000)])];
    let extractor = stub(&uploads, false);
    refresh_channel(db, &extractor, &reqwest::Client::new(), &base, "UCtest")
        .await
        .expect("the refresh succeeds");
    let _request = task.await.expect("the server task ends");

    let ids = ["bbbbbbbbbbb".to_string(), "ccccccccccc".to_string()];
    let flags = db
        .item_flags("youtube", &ids)
        .await
        .expect("the flags read");
    assert_eq!(
        flags.get("bbbbbbbbbbb").and_then(|f| f.members_only),
        Some(true),
        "the badge is recorded: {flags:?}"
    );
    assert!(
        !flags.contains_key("ccccccccccc"),
        "an unbadged item stays unknown"
    );
    let stored = db
        .latest_feed_items(&["UCtest".to_string()], 10)
        .await
        .expect("the stored items read");
    assert!(
        stored[0].payload.get("membersOnly").is_none(),
        "the Piped payload is unchanged: {}",
        stored[0].payload
    );
    test_db.drop_schema().await;
}

async fn serve_body(listener: TcpListener, body: String) -> String {
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    serve_raw_response(listener, response).await
}

pub(crate) fn http_error_response(status: u16, reason: &str) -> String {
    format!("HTTP/1.1 {status} {reason}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
}

pub(crate) async fn bind_listener() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("the test server binds");
    let addr = listener
        .local_addr()
        .expect("the bound server has an address");
    (listener, format!("http://{addr}"))
}
