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
    /// Guest (fresh) fetches made.
    fresh: AtomicUsize,
    /// The signed-in answer's error, if it fails (sabr-web-4 tests).
    signed_in_error: Option<ExtractError>,
    /// What `sabr_untrusted` answers.
    untrusted: bool,
    /// Plain (guest, cacheable) fetches made: the index-seed URLs.
    plain: AtomicUsize,
    /// The guest fresh answer, when it succeeds (skip-seed-1 tests).
    fresh_answer: Option<Streams>,
    /// What `guest_flagged` answers.
    flagged: bool,
}

impl Recorder {
    fn failing_with(fresh_error: ExtractError) -> Arc<Self> {
        Arc::new(Self {
            fresh_error,
            signed_in: AtomicUsize::new(0),
            fresh: AtomicUsize::new(0),
            signed_in_error: None,
            untrusted: false,
            plain: AtomicUsize::new(0),
            fresh_answer: None,
            flagged: false,
        })
    }

    /// A recorder whose signed-in fetch fails with `error`.
    fn refusing_the_viewer(error: ExtractError, untrusted: bool) -> Arc<Self> {
        Arc::new(Self {
            fresh_error: ExtractError::NotFound,
            signed_in: AtomicUsize::new(0),
            fresh: AtomicUsize::new(0),
            signed_in_error: Some(error),
            untrusted,
            plain: AtomicUsize::new(0),
            fresh_answer: None,
            flagged: false,
        })
    }
}

impl Recorder {
    /// A recorder whose guest fresh fetch answers with SABR inputs.
    fn answering_guests() -> Arc<Self> {
        Arc::new(Self {
            fresh_error: ExtractError::NotFound,
            signed_in: AtomicUsize::new(0),
            fresh: AtomicUsize::new(0),
            signed_in_error: None,
            untrusted: false,
            plain: AtomicUsize::new(0),
            fresh_answer: Some(sabr_streams()),
            flagged: true,
        })
    }
}

/// A streams payload with SABR inputs (the session targets an unroutable
/// host: nothing leaves the machine).
fn sabr_streams() -> Streams {
    Streams {
        server_abr_streaming_url: Some("https://sabr.invalid/signed?sqtm=1".to_owned()),
        video_playback_ustreamer_config: Some("cfg".to_owned()),
        video_streams: vec![model::streams::PipedStream {
            mime_type: Some("video/mp4".into()),
            codec: Some("avc1.4d401f".into()),
            video_only: true,
            itag: 137,
            bitrate: 4_000_000,
            ..Default::default()
        }],
        ..Streams::default()
    }
}

impl Extractor for Recorder {
    async fn streams(&self, _id: &VideoId) -> Result<Streams, ExtractError> {
        self.plain.fetch_add(1, Ordering::SeqCst);
        Err(ExtractError::NotFound)
    }

    async fn streams_fresh(&self, _id: &VideoId) -> Result<Streams, ExtractError> {
        self.fresh.fetch_add(1, Ordering::SeqCst);
        match &self.fresh_answer {
            Some(streams) => Ok(streams.clone()),
            None => Err(self.fresh_error.clone()),
        }
    }

    async fn streams_with_credentials(
        &self,
        _id: &VideoId,
        _credentials: &Credentials,
    ) -> Result<Streams, ExtractError> {
        self.signed_in.fetch_add(1, Ordering::SeqCst);
        match &self.signed_in_error {
            Some(error) => Err(error.clone()),
            None => Ok(Streams::default()),
        }
    }

    fn sabr_untrusted(&self) -> bool {
        self.untrusted
    }

    fn guest_flagged(&self) -> bool {
        self.flagged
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
            max_guest_streams: 4,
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
    ExtractError::unavailable("Sign in to confirm your age".to_owned())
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
        ExtractError::unavailable("This video is private".to_owned()),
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

/// fix-guest-cutoff (owner 12-26): the rate layer's cutoff (opened by a
/// guest bot check) no longer stops a signed-in viewer. Their open retries
/// as them, as for a guest wall; it used to be "not retried" (the cutoff
/// stopped signed-in fetches too, so a retry could not have helped).
#[tokio::test]
async fn the_guest_cutoff_is_retried_signed_in() {
    let extractor = Recorder::failing_with(ExtractError::Throttled);
    let _result = serve()
        .open_stream_signed_in(&extractor, &video(), "u1".to_owned(), Some(credentials()))
        .await;
    assert_eq!(
        extractor.signed_in.load(Ordering::SeqCst),
        1,
        "one signed-in fetch"
    );
}

/// sabr-web-4: a kept session is fetched first, for any video; the guest
/// fetch is not made when the viewer's answer came.
#[tokio::test]
async fn a_kept_session_is_fetched_first() {
    let extractor = Recorder::failing_with(ExtractError::NotFound);
    let result = serve()
        .open_stream_kept(&extractor, &video(), "u1".to_owned(), credentials())
        .await;
    assert!(result.is_err(), "no SABR inputs in the fake answer");
    assert_eq!(extractor.signed_in.load(Ordering::SeqCst), 1);
    assert_eq!(extractor.fresh.load(Ordering::SeqCst), 0, "no guest fetch");
}

/// A refused kept session falls back to the guest fetch while the guest
/// path is trusted.
#[tokio::test]
async fn a_refused_kept_session_falls_back_to_the_guest() {
    let refused =
        ExtractError::unavailable("YouTube did not accept the account credentials".to_owned());
    let extractor = Recorder::refusing_the_viewer(refused, false);
    let result = serve()
        .open_stream_kept(&extractor, &video(), "u1".to_owned(), credentials())
        .await;
    assert!(result.is_err());
    assert_eq!(extractor.signed_in.load(Ordering::SeqCst), 1);
    assert_eq!(extractor.fresh.load(Ordering::SeqCst), 1, "the guest fetch");
}

/// Without a trusted guest path the open gives up at once (the manifest
/// then serves plain links), instead of a guest session YouTube refuses
/// after a minute.
#[tokio::test]
async fn a_refused_kept_session_without_a_trusted_guest_gives_up() {
    let refused =
        ExtractError::unavailable("YouTube did not accept the account credentials".to_owned());
    let extractor = Recorder::refusing_the_viewer(refused, true);
    let result = serve()
        .open_stream_kept(&extractor, &video(), "u1".to_owned(), credentials())
        .await;
    assert!(matches!(result, Err(SabrServeError::Unavailable)));
    assert_eq!(extractor.fresh.load(Ordering::SeqCst), 0, "no guest fetch");
}

/// fix-kept-dash: an open from streams the manifest already fetched as
/// the viewer makes no player fetch of its own, signed in or guest.
#[tokio::test]
async fn an_open_from_fetched_streams_fetches_nothing_again() {
    let extractor = Recorder::failing_with(ExtractError::NotFound);
    let result = serve()
        .open_stream_fetched(&extractor, &video(), "u1".to_owned(), Streams::default())
        .await;
    assert!(result.is_err(), "no SABR inputs in the given streams");
    assert_eq!(
        extractor.signed_in.load(Ordering::SeqCst),
        0,
        "no second signed-in fetch"
    );
    assert_eq!(extractor.fresh.load(Ordering::SeqCst), 0, "no guest fetch");
}

/// A recorder whose guests are flagged (or not) and whose guest fresh
/// fetch fails: only the signed-in answer can open.
fn flagged(flagged: bool) -> Arc<Recorder> {
    Arc::new(Recorder {
        fresh_error: ExtractError::NotFound,
        signed_in: AtomicUsize::new(0),
        fresh: AtomicUsize::new(0),
        signed_in_error: None,
        untrusted: false,
        plain: AtomicUsize::new(0),
        fresh_answer: None,
        flagged,
    })
}

/// skip-seed-1: while guests meet the bot check, a signed-in open makes no
/// guest fetch for index-seed URLs; otherwise it still seeds, and a guest
/// open always does.
#[tokio::test]
async fn a_signed_in_open_skips_the_seed_fetch_only_while_flagged() {
    let extractor = flagged(true);
    serve()
        .open_stream_fetched(&extractor, &video(), "u1".to_owned(), sabr_streams())
        .await
        .expect("the session opens from the signed-in answer");
    assert_eq!(
        extractor.plain.load(Ordering::SeqCst),
        0,
        "no guest seed fetch"
    );
    assert_eq!(extractor.fresh.load(Ordering::SeqCst), 0, "no guest fetch");

    let unflagged = flagged(false);
    serve()
        .open_stream_fetched(&unflagged, &video(), "u1".to_owned(), sabr_streams())
        .await
        .expect("the session opens from the signed-in answer");
    assert_eq!(
        unflagged.plain.load(Ordering::SeqCst),
        1,
        "seeds when guests pass"
    );

    let guests = Recorder::answering_guests();
    serve()
        .open_stream(&guests, &video(), "u2".to_owned())
        .await
        .expect("the guest session opens");
    assert_eq!(
        guests.plain.load(Ordering::SeqCst),
        1,
        "a guest open seeds even when flagged"
    );
}

/// A stream opened with a viewer's own cookies or answer is never filed
/// under a shared guest bucket, where every guest of that network would
/// reuse it (security review 12-30): the signed-in opens refuse it, and
/// the wall retry goes without the credentials.
#[tokio::test]
async fn a_guest_bucket_never_gets_a_signed_in_stream() {
    let guest = format!("{ANON_OWNER_PREFIX}192/0/2/24");
    let extractor = flagged(false);
    let fetched = serve()
        .open_stream_fetched(&extractor, &video(), guest.clone(), sabr_streams())
        .await;
    assert!(
        matches!(fetched, Err(SabrServeError::Unavailable)),
        "the viewer's answer is not filed under a guest bucket"
    );
    let kept = serve()
        .open_stream_kept(&extractor, &video(), guest.clone(), credentials())
        .await;
    assert!(
        matches!(kept, Err(SabrServeError::Unavailable)),
        "a kept session is not opened for a guest bucket"
    );
    assert_eq!(
        extractor.signed_in.load(Ordering::SeqCst),
        0,
        "no fetch as the viewer"
    );

    let walled = Recorder::failing_with(age_wall());
    let _result = serve()
        .open_stream_signed_in(&walled, &video(), guest, Some(credentials()))
        .await;
    assert_eq!(
        walled.signed_in.load(Ordering::SeqCst),
        0,
        "no retry as the viewer for a guest bucket"
    );
}
