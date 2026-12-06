//! The signed-in retry of a SABR open (yt-auth-4): only on a guest wall,
//! only with credentials, exactly once. A recording fake extractor; its
//! signed-in answer carries no SABR inputs, so every open still ends as
//! `Unavailable` — the point is which fetches were made.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use extractor::ExtractError;
use model::channel::{Channel, ChannelTabPage, StreamsPage};
use model::comments::CommentsPage;
use model::credentials::Credentials;
use model::music_search::MusicSearchKind;
use model::playlist::Playlist;
use model::search::{SearchFilter, SearchResult};
use sabr::TableLimits;

use super::*;

struct Recorder {
    fresh_error: ExtractError,
    signed_in: AtomicUsize,
}

impl Recorder {
    fn failing_with(fresh_error: ExtractError) -> Arc<Self> {
        Arc::new(Self {
            fresh_error,
            signed_in: AtomicUsize::new(0),
        })
    }
}

impl Extractor for Recorder {
    async fn streams(&self, _id: &VideoId) -> Result<Streams, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn streams_fresh(&self, _id: &VideoId) -> Result<Streams, ExtractError> {
        Err(self.fresh_error.clone())
    }

    async fn streams_with_credentials(
        &self,
        _id: &VideoId,
        _credentials: &Credentials,
    ) -> Result<Streams, ExtractError> {
        self.signed_in.fetch_add(1, Ordering::SeqCst);
        Ok(Streams::default())
    }

    async fn comments(&self, _id: &VideoId) -> Result<CommentsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn comments_next(
        &self,
        _id: &VideoId,
        _next: &str,
    ) -> Result<CommentsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn search(&self, _q: &str, _f: SearchFilter) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn search_next(&self, _next: &str) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn music_search(
        &self,
        _q: &str,
        _kind: MusicSearchKind,
    ) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn music_search_next(&self, _next: &str) -> Result<SearchResult, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn suggestions(&self, _q: &str) -> Result<Vec<String>, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel(&self, _id: &str) -> Result<Channel, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_by_name(&self, _name: &str) -> Result<Channel, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_next(&self, _id: &str, _next: &str) -> Result<StreamsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn channel_tab(
        &self,
        _data: &str,
        _next: Option<&str>,
    ) -> Result<ChannelTabPage, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn playlist(&self, _id: &str) -> Result<Playlist, ExtractError> {
        Err(ExtractError::NotFound)
    }

    async fn playlist_next(&self, _id: &str, _next: &str) -> Result<StreamsPage, ExtractError> {
        Err(ExtractError::NotFound)
    }
}

fn serve() -> SabrServe {
    SabrServe::new(
        TableLimits {
            max_streams_total: 4,
            max_streams_per_user: 2,
            idle_timeout: Duration::from_secs(10),
        },
        false,
        extractor::SabrPlayerClient::Ios,
    )
}

fn video() -> VideoId {
    VideoId::try_new("aaaaaaaaaaa").expect("a valid id")
}

fn credentials() -> Credentials {
    // A fake cookie, not a credential.
    Credentials::from_cookie_header("SAPISID=fake; SID=fake").expect("non-blank")
}

fn age_wall() -> ExtractError {
    ExtractError::Unavailable {
        reason: "Sign in to confirm your age".to_owned(),
    }
}

#[tokio::test]
async fn a_guest_wall_is_retried_once_as_the_viewer() {
    let extractor = Recorder::failing_with(age_wall());
    let result = serve()
        .open_stream_signed_in(&extractor, &video(), "u1".to_owned(), Some(credentials()))
        .await;
    assert!(result.is_err(), "no SABR inputs in the fake answer");
    assert_eq!(extractor.signed_in.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn without_credentials_there_is_no_retry() {
    let extractor = Recorder::failing_with(age_wall());
    let result = serve()
        .open_stream_signed_in(&extractor, &video(), "u1".to_owned(), None)
        .await;
    assert!(result.is_err());
    assert_eq!(extractor.signed_in.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn other_failures_are_not_retried_signed_in() {
    for error in [
        ExtractError::NotFound,
        ExtractError::Throttled,
        ExtractError::Unavailable {
            reason: "This video is private".to_owned(),
        },
    ] {
        let extractor = Recorder::failing_with(error.clone());
        let result = serve()
            .open_stream_signed_in(&extractor, &video(), "u1".to_owned(), Some(credentials()))
            .await;
        assert!(result.is_err());
        assert_eq!(
            extractor.signed_in.load(Ordering::SeqCst),
            0,
            "{error:?} is not a guest wall"
        );
    }
}
