use std::sync::Mutex;

use model::credentials::Credentials;

use crate::extract_error::UnavailableKind;
use crate::{Playability, PlayabilityRecorder};

use super::*;

/// A stub whose `streams` answers by video id: one plays, one is
/// age-restricted, one members-only, one bot-walled.
#[derive(Default)]
struct PlayabilityStub {
    calls: Arc<AtomicUsize>,
}

fn id(text: &str) -> VideoId {
    VideoId::try_new(text).expect("a valid video ID")
}

impl Extractor for PlayabilityStub {
    async fn streams(&self, id: &VideoId) -> Result<Streams, ExtractError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        match id.as_str() {
            "aaaaaaaaaaa" => Ok(Streams::default()),
            "bbbbbbbbbbb" => Err(ExtractError::Unavailable {
                reason: "Sign in to confirm your age".to_owned(),
                kind: UnavailableKind::AgeRestricted,
            }),
            "ccccccccccc" => Err(ExtractError::Unavailable {
                reason: "Join this channel to get access to members-only content".to_owned(),
                kind: UnavailableKind::MembersOnly,
            }),
            _ => Err(ExtractError::unavailable(
                "Sign in to confirm you're not a bot",
            )),
        }
    }

    async fn comments(&self, _id: &VideoId) -> Result<CommentsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    /// A member's signed-in fetch plays what guests may not.
    async fn streams_with_credentials(
        &self,
        _id: &VideoId,
        _credentials: &Credentials,
    ) -> Result<Streams, ExtractError> {
        Ok(Streams::default())
    }

    async fn comments_next(
        &self,
        _id: &VideoId,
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
        Err(ExtractError::NotFound)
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
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(ChannelTabPage::default())
    }

    async fn playlist(&self, _id: &str) -> Result<Playlist, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn playlist_next(&self, _id: &str, _nextpage: &str) -> Result<StreamsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }
}

/// Collects every record it is given.
#[derive(Default)]
struct Collect(Mutex<Vec<(String, Playability)>>);

impl PlayabilityRecorder for Collect {
    fn record(&self, video_id: &VideoId, playability: Playability) {
        self.0
            .lock()
            .expect("the lock is not poisoned")
            .push((video_id.as_str().to_owned(), playability));
    }
}

#[tokio::test]
async fn upstream_answers_are_recorded_once() {
    let stub = PlayabilityStub::default();
    let calls = stub.calls.clone();
    let recorder = Arc::new(Collect::default());
    let extractor = CachedExtractor::new(stub, CacheConfig::default())
        .with_playability_recorder(recorder.clone());

    for _ in 0..2 {
        for video in ["aaaaaaaaaaa", "bbbbbbbbbbb", "ccccccccccc", "ddddddddddd"] {
            let _ignored = extractor.streams(&id(video)).await;
        }
    }

    let records = recorder.0.lock().expect("the lock is not poisoned").clone();
    assert!(
        records.contains(&("aaaaaaaaaaa".to_owned(), Playability::Playable)),
        "a played video is recorded: {records:?}"
    );
    assert!(records.contains(&("bbbbbbbbbbb".to_owned(), Playability::AgeRestricted)));
    assert!(records.contains(&("ccccccccccc".to_owned(), Playability::MembersOnly)));
    assert!(
        !records.iter().any(|(video, _)| video == "ddddddddddd"),
        "a bot wall teaches nothing: {records:?}"
    );
    let played = records
        .iter()
        .filter(|(video, _)| video == "aaaaaaaaaaa")
        .count();
    assert_eq!(played, 1, "a cached answer is not recorded again");
    assert!(calls.load(Ordering::SeqCst) >= 5, "the stub answered");
}

/// decisions-f (item 23): the flags are shown to every member, so only
/// guest answers teach them; a signed-in answer (a member plays a
/// members-only video) is never recorded.
#[tokio::test]
async fn signed_in_answers_are_not_recorded() {
    let recorder = Arc::new(Collect::default());
    let extractor = CachedExtractor::new(PlayabilityStub::default(), CacheConfig::default())
        .with_playability_recorder(recorder.clone());
    let credentials = Credentials::from_cookie_header("SAPISID=fake").expect("a cookie");
    let played = extractor
        .streams_with_credentials(&id("ccccccccccc"), &credentials)
        .await;
    assert!(played.is_ok(), "the member's fetch plays");
    let records = recorder.0.lock().expect("the lock is not poisoned").clone();
    assert!(records.is_empty(), "nothing recorded: {records:?}");
}

#[test]
fn text_markers_classify_without_a_kind() {
    let members = ExtractError::unavailable("This video is available to this channel's members");
    assert!(members.is_members_only());
    assert_eq!(
        members.unavailable_kind(),
        Some(UnavailableKind::MembersOnly)
    );
    let age = ExtractError::unavailable("This video may be inappropriate for some users.");
    assert_eq!(age.unavailable_kind(), Some(UnavailableKind::AgeRestricted));
    assert_eq!(
        ExtractError::NotFound.unavailable_kind(),
        Some(UnavailableKind::Removed)
    );
    assert_eq!(ExtractError::Throttled.unavailable_kind(), None);
    let wall = ExtractError::unavailable("Sign in to confirm you're not a bot");
    assert_eq!(wall.unavailable_kind(), Some(UnavailableKind::Other));
    assert_eq!(Playability::of(&Err(wall)), None);
}

/// lib-6: `channel_tab_fresh` always asks upstream and leaves the cache
/// alone; plain `channel_tab` reads stay cached.
#[tokio::test]
async fn channel_tab_fresh_skips_the_cache() {
    let stub = PlayabilityStub::default();
    let calls = stub.calls.clone();
    let extractor = CachedExtractor::new(stub, CacheConfig::default());
    for _ in 0..2 {
        extractor.channel_tab("tab", None).await.expect("a page");
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1, "plain reads are cached");
    for _ in 0..2 {
        extractor
            .channel_tab_fresh("tab", None)
            .await
            .expect("a page");
    }
    assert_eq!(calls.load(Ordering::SeqCst), 3, "fresh reads go upstream");
    extractor.channel_tab("tab", None).await.expect("a page");
    assert_eq!(
        calls.load(Ordering::SeqCst),
        3,
        "the cached entry is untouched"
    );
}
