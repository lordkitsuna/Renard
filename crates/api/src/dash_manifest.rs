//! GET /x/dash/{videoId}.mpd: a server-generated DASH manifest built from
//! the adaptive (video-only and audio-only) streams of the streams endpoint,
//! with every media URL pointing at the local proxy (phase 5d-2a).

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::http::header;
use axum::response::Response;

use extractor::ExtractError;
use extractor::Extractor;
use model::credentials::Credentials;
use model::streams::PipedStream;
use model::streams::Streams;
use model::video_id::VideoId;
use sabr::FormatDescription;
use sabr::FormatId;
use sabr::StreamReadiness;
use uuid::Uuid;

use crate::api_error::ApiError;
use crate::client_addr::PeerAddr;
use crate::config::ApiState;
use crate::sabr_manifest::SABR_MANIFEST_DRIVE;
use crate::sabr_manifest::SABR_MANIFEST_POLL;
use crate::sabr_manifest::SABR_MANIFEST_WAIT;
use crate::sabr_manifest::build_sabr_mpd;
use crate::sabr_serve::SabrSegmentSource;
use crate::sabr_serve::SabrServeError;
use crate::stream_urls::proxy_streams;

/// The AdaptationSet a representation belongs to: original audio (and
/// all video) sorts before dubbed audio, then base MIME type, codec
/// family and the audio track (empty for video). One set per audio track
/// keeps languages apart, so the player never mixes them by bitrate.
type SetKey = (TrackRank, String, String, String);

/// Original audio, or video, or audio without track information.
const MAIN_TRACK: TrackRank = 0;
/// A dubbed, descriptive or other secondary audio track.
const OTHER_TRACK: TrackRank = 1;
type TrackRank = u8;

/// One representation collected from a usable adaptive stream.
#[derive(Clone)]
struct Representation {
    itag: i32,
    codecs: String,
    bandwidth: i64,
    width: Option<i32>,
    height: Option<i32>,
    frame_rate: Option<i32>,
    /// Audio track locale for `lang`, when known.
    lang: Option<String>,
    url: String,
    init_range: (i32, i32),
    index_range: (i32, i32),
}

/// Whether a plain manifest could be built: a separate video or audio
/// format with a link. A muxed format alone (itag 18, which signed-in web
/// answers carry next to their SABR formats) is not one, so such a video
/// counts as SABR-only here (fix-plain-404: after a restart the app's
/// `?plain=1` recovery got "No DASH streams" until it asked without it).
pub(crate) fn has_plain_dash_links(streams: &Streams) -> bool {
    streams
        .video_streams
        .iter()
        .any(|stream| stream.video_only && stream.has_url())
        || streams.audio_streams.iter().any(PipedStream::has_url)
}

/// Whether the DASH route tries SABR (web-4): always for a SABR-only
/// video (nothing else can play it); otherwise only with `prefer_sabr`
/// and when SABR is not `declined` (the player asked for the plain links
/// with `?plain=1`, or the attestor holds no fresh trusted visitor).
fn sabr_wanted(sabr_only: bool, prefer_sabr: bool, declined: bool) -> bool {
    sabr_only || (prefer_sabr && !declined)
}

/// How a SABR open uses the viewer's own YouTube session.
enum Viewer {
    /// The streams passed along were fetched AS the viewer (their kept
    /// session, or their cookies after a guest wall): the open uses that
    /// answer (fix-kept-dash).
    Fetched,
    /// Stored cookies, if any: only after a guest wall (yt-auth-4).
    OnWall(Option<Credentials>),
}

/// The optional query of the DASH route.
#[derive(Debug, Default, serde::Deserialize)]
pub struct DashQuery {
    /// Any value: serve the plain-links manifest, never SABR (unless the
    /// video has only SABR formats).
    plain: Option<String>,
}

/// The GET /x/dash/{videoId}.mpd handler: fetches the stream metadata through
/// the extractor (so every URL is already proxied) and returns a static
/// on-demand MPD. Videos whose only adaptive formats are SABR ones (and any
/// video, when `prefer_sabr` is configured) get a SABR-backed MPD whose URLs
/// point at the `/proxy/sabr/...` routes. Live videos or videos without
/// usable adaptive streams give a 404; the client then falls back to the
/// native player.
pub async fn dash_manifest<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    peer: PeerAddr,
    Path(video_id): Path<String>,
    Query(query): Query<DashQuery>,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    // The route captures the whole file name, `videoId.mpd` (axum does not
    // allow a literal suffix after a path parameter).
    let id = video_id
        .strip_suffix(".mpd")
        .ok_or_else(|| ApiError::invalid_request("missing .mpd suffix"))?;
    let video_id =
        VideoId::try_new(id).map_err(|_| ApiError::invalid_request("invalid video ID"))?;
    let viewer = crate::sabr_proxy::viewer_id(&state, &headers).await;
    // decisions-f2: the watch page fetched this viewer's signed-in answer
    // moments ago and left it here; only for the same viewer.
    let handed = viewer
        .and_then(|user| crate::x_youtube_cookies::take_player_handoff(&state, user, &video_id));
    // The kept session's failure, when it ran (fix-kept-once).
    let mut kept_error = None;
    // fix-resume-refetch: the viewer whose answer from an earlier request
    // is reused (a resume after a pause asks YouTube nothing).
    let mut reused_for = None;
    let signed_in = match (handed, viewer) {
        (Some(streams), _) => Some(streams),
        (None, Some(user)) => {
            if let Some(streams) =
                crate::x_youtube_cookies::reusable_answer(&state, user, &video_id)
            {
                reused_for = Some(user);
                Some(streams)
            } else {
                match fetch_as_kept(&state, &headers, &video_id, user).await {
                    Some(Ok(streams)) => Some(streams),
                    Some(Err(error)) => {
                        kept_error = Some(error);
                        None
                    }
                    None => None,
                }
            }
        }
        (None, None) => None,
    };
    // Whether the streams below were fetched as the viewer (their kept
    // session, or the watch page's signed-in answer).
    let as_viewer = signed_in.is_some();
    let streams = match signed_in {
        Some(streams) => streams,
        None => match Box::pin(state.extractor.streams(&video_id)).await {
            Ok(streams) => streams,
            // A guest wall (sign-in, bot or age, or the guest cutoff a bot
            // check opened): a signed-in viewer with stored YouTube cookies gets one retry
            // AS themselves, served through their own SABR stream
            // (yt-auth-4; fix-guest-cutoff).
            // fix-kept-once: no second signed-in request after the kept
            // session asked as the viewer; their lasting refusal stands.
            Err(error) if error.is_guest_refusal() && kept_error.is_some() => {
                let answer = crate::viewer_streams::kept_answer(kept_error, &error);
                return Err(answer.unwrap_or(error).into());
            }
            Err(error) if error.is_guest_refusal() => {
                return match on_wall_dash(&state, &headers, peer, &video_id).await {
                    Some(response) => Ok(response),
                    // No stored cookies, or the signed-in retry failed
                    // too: the viewer sees YouTube's original refusal.
                    None => Err(error.into()),
                };
            }
            Err(error) => return Err(error.into()),
        },
    };
    // SABR-only videos have no format with a link (fix-sabr-only: their
    // formats are kept with an empty URL); with `prefer_sabr` every video
    // takes the SABR path when it can.
    // A muxed link next to SABR formats counts as SABR-only too
    // (fix-plain-404); without SABR inputs it stays the plain 404.
    let sabr_only = !streams.livestream
        && (!streams.has_plain_links()
            || (!has_plain_dash_links(&streams) && streams.server_abr_streaming_url.is_some()));
    // web-4: `?plain=1` is the player's recovery after a SABR stream died
    // mid-playback; a SABR-only video has nothing else to offer.
    let plain_asked = query.plain.is_some();
    // web-4: without a fresh attested visitor a web-client SABR session
    // is refused after about a minute: plain links play the whole video.
    // decisions-f: a guest who would get SABR keeps the attestor
    // refreshing, and wakes it after an idle spell, even when this answer
    // falls back to plain links for want of a trusted visitor.
    if !as_viewer && sabr_wanted(sabr_only, state.sabr.prefer_sabr(), plain_asked) {
        state.extractor.note_guest_sabr();
    }
    let untrusted = state.extractor.sabr_untrusted();
    if !as_viewer && untrusted && !sabr_only && state.sabr.prefer_sabr() && !plain_asked {
        sabr_fallback_warning(
            &video_id,
            "the attestor has no fresh trusted visitor (see the attestor log lines)",
        );
    }
    // A kept session needs neither `prefer_sabr` nor the attestor: the
    // signed-in session is trusted on its own (2026-12-24).
    if as_viewer {
        if sabr_only || !plain_asked {
            let answer =
                sabr_dash(&state, &headers, peer, &video_id, &streams, Viewer::Fetched).await;
            // A reused answer whose SABR stream did not open is not offered
            // again: the next request asks YouTube. (`None` without SABR
            // inputs only means "serve the plain links".)
            let failed = match &answer {
                Some(result) => result.is_err(),
                None => streams.server_abr_streaming_url.is_some(),
            };
            if failed {
                forget_reused(&state, reused_for, &video_id);
            }
            if let Some(response) = answer {
                return response;
            }
        }
    } else if sabr_wanted(
        sabr_only,
        state.sabr.prefer_sabr(),
        plain_asked || untrusted,
    ) && let Some(response) = sabr_dash(
        &state,
        &headers,
        peer,
        &video_id,
        &streams,
        Viewer::OnWall(crate::x_youtube_cookies::viewer_credentials(&state, &headers).await),
    )
    .await
    {
        return response;
    }
    // `prefer_sabr` failed or produced nothing usable: fall through to
    // the plain manifest. A SABR-only video has no plain fallback, so
    // the `None` case below turns into the 404.
    let streams = proxy_streams(
        streams,
        &state.public_url_proxy_base,
        state.hash_secret.as_deref(),
    );
    let xml = build_mpd(&streams, &state.public_url_proxy_base)
        .ok_or_else(|| ApiError::not_found("No DASH streams for this video"))?;
    Ok(dash_response(xml))
}

/// fix-resume-refetch: drops the reused answer of `user` (when one was
/// reused) after it failed to play, so the next request fetches afresh.
fn forget_reused<E>(state: &ApiState<E>, user: Option<Uuid>, video_id: &VideoId) {
    if let Some(user) = user {
        state
            .youtube_cookies
            .kept_answers
            .drop_answer(user, video_id.as_str());
    }
}

/// sabr-web-4: a viewer whose session the keeper holds watches every
/// video as themselves. fix-kept-streams: their streams are fetched as
/// themselves, without a guest fetch first (from a flagged address it only
/// meets the bot check); the manifest takes each format's metadata from
/// them, so they must be real ones. `None` when the keeper holds no
/// session of `user`; a failure is logged and returned, and the caller
/// takes the guest path.
async fn fetch_as_kept<E>(
    state: &ApiState<E>,
    headers: &HeaderMap,
    video_id: &VideoId,
    user: Uuid,
) -> Option<Result<Streams, ExtractError>>
where
    E: Extractor + Send + Sync + 'static,
{
    let credentials = crate::x_youtube_cookies::kept_user_credentials(state, user).await?;
    let fetched = Box::pin(
        state
            .extractor
            .streams_with_credentials(video_id, &credentials),
    )
    .await;
    crate::x_youtube_cookies::note_signed_in(state, headers, video_id, fetched.as_ref()).await;
    if let Err(error) = &fetched {
        crate::viewer_streams::signed_in_warning(
            video_id,
            "kept session's fetch for the manifest",
            error,
        );
    }
    Some(fetched)
}

/// The SABR-backed answer for this video: `None` means "not applicable,
/// use the plain manifest" (only reachable when plain streams exist).
/// `Some(Err(...))` is the final answer for a SABR-only video.
async fn sabr_dash<E>(
    state: &ApiState<E>,
    headers: &HeaderMap,
    peer: PeerAddr,
    video_id: &VideoId,
    streams: &Streams,
    viewer: Viewer,
) -> Option<Result<Response, ApiError>>
where
    E: Extractor + Send + Sync + 'static,
{
    let plain_exist = has_plain_dash_links(streams);
    let owner = crate::sabr_proxy::owner_for(state, headers, peer.0).await;
    // The open runs in its own task: a client that gives up (the player
    // retries a manifest after 10 s) must not cancel it. On a fresh data
    // dir the first open takes ~15 s, and every cancelled attempt started
    // over, so the first SABR video never played (2026-12-19). A retry
    // waits on the same table gate and gets the finished stream.
    let sabr = Arc::clone(&state.sabr);
    let extractor = Arc::clone(&state.extractor);
    let id = video_id.clone();
    let fetched = streams.clone();
    let started = tokio::time::Instant::now();
    let opening = tokio::spawn(async move {
        match viewer {
            Viewer::Fetched => {
                sabr.open_stream_fetched(&extractor, &id, owner, fetched)
                    .await
            }
            Viewer::OnWall(credentials) => {
                sabr.open_stream_signed_in(&extractor, &id, owner, credentials)
                    .await
            }
        }
    });
    let open = match opening.await.unwrap_or(Err(SabrServeError::Unavailable)) {
        Ok(open) => open,
        Err(error) => {
            let full = crate::sabr_proxy::serve_full_response(&error);
            return match (plain_exist, full) {
                (true, _) => {
                    sabr_fallback_warning(
                        video_id,
                        &format!("the stream did not open ({error:?})"),
                    );
                    None
                }
                (false, Some(response)) => Some(Ok(response)),
                (false, None) => Some(Err(error.into())),
            };
        }
    };
    let opened = tokio::time::Instant::now();
    let waited = wait_for_timeline(&open.source).await;
    slow_start_note(
        video_id,
        started,
        opened,
        waited.announced_until,
        open.source.ad_break_scheduled(),
    );
    let Some(formats) = waited.formats else {
        // The session ended or never answered (e.g. YouTube marked the
        // stream protected): the plain manifest, when there is one.
        if plain_exist {
            sabr_fallback_warning(
                video_id,
                "YouTube ended the session before describing the stream \
                 (usually a missing or refused PO token)",
            );
            return None;
        }
        return Some(Err(ApiError::service_unavailable(
            "the stream is not ready yet; retry shortly",
        )));
    };
    // A session that delivered less than the plain links offer (no audio
    // yet, or only the bottom of the ladder) would play worse than them.
    if plain_exist && let Some(reason) = crate::sabr_manifest::incomplete_reason(&formats, streams)
    {
        sabr_fallback_warning(video_id, &reason);
        return None;
    }
    match build_sabr_manifest(state, formats, streams, open.sid).await {
        Some(xml) => Some(Ok(dash_response(xml))),
        None => {
            if plain_exist {
                sabr_fallback_warning(video_id, "the session described no usable format");
                return None;
            }
            // The session opened but the stream never described anything
            // the player could use; say so instead of 404ing a video that
            // does exist.
            Some(Err(ApiError::service_unavailable(
                "the stream is not ready yet; retry shortly",
            )))
        }
    }
}

/// From this many segment URLs on, the SABR manifest is built on the
/// blocking pool (decisions-f2): a two-hour ladder signs some 30,000 URLs
/// into 4-5 MB, which would hold an async worker for tens of
/// milliseconds; a short video's few hundred stay inline.
const BLOCKING_BUILD_URLS: usize = 2_000;

/// [`build_sabr_mpd`] for stream `sid`, signed now, off the async workers
/// for a large manifest. `None` as there, or when the build task failed.
async fn build_sabr_manifest<E>(
    state: &ApiState<E>,
    formats: Vec<FormatDescription>,
    streams: &Streams,
    sid: String,
) -> Option<String> {
    // The same clock the segment routes verify `expire` against.
    let now_secs = crate::sabr_proxy::wall_now_secs();
    let proxy_base = &state.public_url_proxy_base;
    let secret = state.hash_secret.as_deref();
    if crate::sabr_manifest::estimated_urls(&formats, streams) < BLOCKING_BUILD_URLS {
        return build_sabr_mpd(&formats, streams, &sid, proxy_base, secret, now_secs);
    }
    let streams = streams.clone();
    let proxy_base = proxy_base.clone();
    let secret = state.hash_secret.clone();
    tokio::task::spawn_blocking(move || {
        build_sabr_mpd(
            &formats,
            &streams,
            &sid,
            &proxy_base,
            secret.as_deref(),
            now_secs,
        )
    })
    .await
    .ok()
    .flatten()
}

/// A start slower than this gets a line naming where the time went.
const SLOW_START: std::time::Duration = std::time::Duration::from_secs(2);

/// One info line when a SABR manifest took longer than [`SLOW_START`]:
/// the time to open the stream (player answer, PO token, session), the
/// wait YouTube announced before its first media (a wait ticket, counted
/// from the open), whether the player answer scheduled an ad (the wait is
/// then the ad break) and the time until the stream described its formats.
fn slow_start_note(
    video_id: &VideoId,
    started: tokio::time::Instant,
    opened: tokio::time::Instant,
    server_wait_until: Option<tokio::time::Instant>,
    ad_break_scheduled: bool,
) {
    let described = tokio::time::Instant::now();
    if described.duration_since(started) < SLOW_START {
        return;
    }
    let announced = server_wait_until.map_or_else(
        || "none".to_owned(),
        |until| format!("{} ms", until.saturating_duration_since(opened).as_millis()),
    );
    let timestamp = time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default();
    eprintln!(
        "{timestamp} INFO sabr: {} slow start: open {} ms, announced wait {announced}, \
         ad break scheduled {ad_break_scheduled}, described after {} ms more",
        video_id.as_str(),
        opened.duration_since(started).as_millis(),
        described.duration_since(opened).as_millis(),
    );
}

/// One warn line when a video that could use SABR gets the plain
/// manifest instead, naming why (the video id is public; no URL, token or
/// cookie is ever part of `reason`).
fn sabr_fallback_warning(video_id: &VideoId, reason: &str) {
    let timestamp = time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default();
    eprintln!(
        "{timestamp} WARN sabr: {} falls back to plain stream links: {reason}",
        video_id.as_str()
    );
}

/// The signed-in retry after a guest wall: the viewer's stored (or kept)
/// cookies fetch their streams, and their own SABR stream serves them;
/// when SABR is not usable for them (it failed, or would play worse), the
/// plain manifest of those signed-in links, like the kept path
/// (fix-wall-plain: the working signed-in answer used to be thrown away
/// and the viewer got the guest refusal). `None` when they have no
/// cookies, the signed-in fetch failed, or neither manifest can be built.
async fn on_wall_dash<E>(
    state: &ApiState<E>,
    headers: &HeaderMap,
    peer: PeerAddr,
    video_id: &VideoId,
) -> Option<Response>
where
    E: Extractor + Send + Sync + 'static,
{
    let credentials = crate::x_youtube_cookies::viewer_credentials(state, headers).await?;
    let fetched = Box::pin(
        state
            .extractor
            .streams_with_credentials(video_id, &credentials),
    )
    .await;
    crate::x_youtube_cookies::note_signed_in(state, headers, video_id, fetched.as_ref()).await;
    let streams = match fetched {
        Ok(streams) => streams,
        Err(error) => {
            crate::viewer_streams::signed_in_warning(
                video_id,
                "signed-in manifest retry after a guest wall",
                &error,
            );
            return None;
        }
    };
    match sabr_dash(state, headers, peer, video_id, &streams, Viewer::Fetched).await {
        Some(Ok(response)) => Some(response),
        // A SABR-only answer whose stream did not open: nothing plain.
        Some(Err(_)) => None,
        None => {
            let streams = proxy_streams(
                streams,
                &state.public_url_proxy_base,
                state.hash_secret.as_deref(),
            );
            build_mpd(&streams, &state.public_url_proxy_base).map(dash_response)
        }
    }
}

/// What [`wait_for_timeline`] ended with: the format snapshot (see there)
/// and the end of the last wait YouTube announced, for the slow-start note.
struct TimelineWait {
    formats: Option<Vec<FormatDescription>>,
    announced_until: Option<tokio::time::Instant>,
}

/// Poll the stream until every format YouTube has announced (a
/// `FORMAT_INITIALIZATION_METADATA` part arrived) can carry a
/// Representation (init received and a measured segment duration), or the
/// wait budget runs out. Returns the final format snapshot, or `None`
/// when the session ended or gave no answer at all within the budget
/// (formats seeded from the index alone do not make a session usable:
/// YouTube may still refuse it, sabr-ladder-1). A fresh SABR
/// session is passive — YouTube only pushes media for formats it has
/// selected — so this drives formats whose timeline already exists but
/// are not usable yet (one `get_segment`/`get_init` each, capped by
/// [`SABR_MANIFEST_DRIVE`]); formats still waiting for their init push
/// are only polled. A failed drive is not the caller's problem, the loop
/// simply moves on.
async fn wait_for_timeline(source: &Arc<dyn SabrSegmentSource>) -> TimelineWait {
    /// The stream-layer id for one described format.
    fn format_id(format: &FormatDescription) -> FormatId {
        FormatId {
            itag: format.key.itag,
            last_modified: format.key.last_modified,
            xtags: format.xtags.clone(),
        }
    }
    /// Whether one format can already carry a Representation: an init
    /// and at least one segment whose duration is known — given by the
    /// server or measured as the start-time delta to the next segment
    /// (the same rule `sabr_manifest::representation` plans by).
    fn usable(format: &FormatDescription) -> bool {
        if !format.has_init {
            return false;
        }
        format.timeline.iter().any(|entry| entry.duration_ms > 0)
            || format
                .timeline
                .windows(2)
                .any(|pair| pair[1].start_ms > pair[0].start_ms)
    }
    let mut deadline = tokio::time::Instant::now() + SABR_MANIFEST_WAIT;
    let mut driven: Vec<i32> = Vec::new();
    let mut announced_until = None;
    loop {
        let readiness = source.readiness();
        if readiness == StreamReadiness::Ended {
            return TimelineWait {
                formats: None,
                announced_until,
            };
        }
        // YouTube's wait ticket (4–24 s before the first media, 2026-12-24)
        // would otherwise run the budget out and drop SABR for plain links.
        if let Some(until) = source.server_wait_until() {
            announced_until = Some(until);
            deadline = deadline.max(until + SABR_MANIFEST_WAIT);
        }
        if readiness == StreamReadiness::Pending {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                return TimelineWait {
                    formats: None,
                    announced_until,
                };
            }
            tokio::time::sleep(SABR_MANIFEST_POLL.min(remaining)).await;
            continue;
        }
        let formats = source.formats();
        // The plan is settled once every ANNOUNCED format can carry a
        // Representation and at least one can. YouTube sends
        // FORMAT_INITIALIZATION_METADATA (which gives a format its mime)
        // immediately before it pushes that format's init segment and
        // timeline, so an announced-but-not-yet-usable format means the
        // push is in flight: returning at the FIRST usable format
        // shipped an audio-only MPD while the video's announcement had
        // landed and its init had not (measured live 2026-12-02).
        // Formats YouTube never announced are its own ABR's business —
        // waiting on them would make every request burn the budget — so
        // they stay out of the manifest as before.
        let any_usable = formats.iter().any(usable);
        let announced_settled = formats
            .iter()
            .all(|format| format.mime_type.is_none() || usable(format));
        if any_usable && announced_settled {
            return TimelineWait {
                formats: Some(formats),
                announced_until,
            };
        }
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return TimelineWait {
                formats: Some(formats),
                announced_until,
            };
        }
        // An announced format with no timeline yet cannot be steered:
        // its init push is in flight and a segment request on an empty
        // timeline is a wait that would eat the budget. Poll instead.
        let announced_pending = formats.iter().any(|format| {
            format.mime_type.is_some() && !usable(format) && format.timeline.is_empty()
        });
        let target = (!announced_pending).then(|| {
            formats.iter().find(|format| {
                !usable(format) && !format.timeline.is_empty() && !driven.contains(&format.key.itag)
            })
        });
        let Some(target) = target.flatten() else {
            tokio::time::sleep(SABR_MANIFEST_POLL.min(remaining)).await;
            continue;
        };
        driven.push(target.key.itag);
        let id = format_id(target);
        let has_init = target.has_init;
        // The first segment the timeline lists: media segments are
        // numbered from 1 (sequence 0 never comes, so asking for it only
        // ran the drive's 2 s out).
        let first = target.timeline.first().map_or(1, |entry| entry.sequence);
        let _ = tokio::time::timeout(SABR_MANIFEST_DRIVE.min(remaining), async {
            if has_init {
                source.get_segment(&id, first).await
            } else {
                source.get_init(&id).await
            }
        })
        .await;
    }
}

/// The 200 response of the handler.
fn dash_response(xml: String) -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/dash+xml")
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from(xml))
        .expect("static headers and a string body always build")
}

/// The static on-demand MPD for `streams`, or None when the video is live or
/// no adaptive stream has a usable URL and byte ranges. `proxy_base` is the
/// configured public proxy base: a stream URL that is neither a relative
/// `/proxy/` path nor under it is dropped, so the manifest never points a
/// browser directly at an upstream host.
pub(crate) fn build_mpd(streams: &Streams, proxy_base: &str) -> Option<String> {
    if streams.livestream {
        return None;
    }
    let mut video: BTreeMap<SetKey, Vec<Representation>> = BTreeMap::new();
    let mut audio: BTreeMap<SetKey, Vec<Representation>> = BTreeMap::new();
    // Muxed entries (videoOnly = false) carry no separate audio; only the
    // video-only entries form the video representations.
    for stream in &streams.video_streams {
        if stream.video_only {
            add(&mut video, stream, proxy_base);
        }
    }
    for stream in &streams.audio_streams {
        add(&mut audio, stream, proxy_base);
    }
    if video.is_empty() && audio.is_empty() {
        return None;
    }
    let duration_attr = if streams.duration >= 0 {
        format!(" mediaPresentationDuration=\"PT{}S\"", streams.duration)
    } else {
        String::new()
    };
    let mut xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <MPD xmlns=\"urn:mpeg:dash:schema:mpd:2011\" \
         profiles=\"urn:mpeg:dash:profile:isoff-on-demand:2011\" \
         type=\"static\" minBufferTime=\"PT1.5S\"{duration_attr}>\n\
         <Period>\n"
    );
    for (sets, content_type) in [(&video, "video"), (&audio, "audio")] {
        // Roles only matter when a video has more than one audio track:
        // the original is "main" (Shaka picks it by default), the rest
        // "dub". A single track keeps the plain set.
        let several_tracks = content_type == "audio"
            && sets
                .keys()
                .map(|(_, _, _, track)| track)
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                > 1;
        for ((rank, base_mime, _family, _track), reps) in sets {
            let mut reps = (*reps).clone();
            // Representations are ordered by ascending bandwidth; the sort is
            // stable, so itag order within equal bandwidth is preserved.
            reps.sort_by_key(|rep| rep.bandwidth);
            let lang = if content_type == "audio" {
                reps.iter().find_map(|rep| rep.lang.as_deref())
            } else {
                None
            };
            let lang_attr = lang
                .map(|lang| format!(" lang=\"{}\"", xml_escape(lang)))
                .unwrap_or_default();
            xml.push_str(&format!(
                "<AdaptationSet contentType=\"{content_type}\" \
                 mimeType=\"{base_mime}\"{lang_attr}>\n"
            ));
            if several_tracks {
                let role = if *rank == MAIN_TRACK { "main" } else { "dub" };
                xml.push_str(&format!(
                    "<Role schemeIdUri=\"urn:mpeg:dash:role:2011\" value=\"{role}\"/>\n"
                ));
            }
            for rep in &reps {
                xml.push_str(&format!("{}\n", representation_xml(rep, content_type)));
            }
            xml.push_str("</AdaptationSet>\n");
        }
    }
    xml.push_str("</Period>\n</MPD>\n");
    Some(xml)
}

/// Adds `stream` to `sets` under its (base MIME type, codec family) key,
/// skipping unusable streams and duplicate itags within the set.
fn add(sets: &mut BTreeMap<SetKey, Vec<Representation>>, stream: &PipedStream, proxy_base: &str) {
    let Some((key, rep)) = representation(stream, proxy_base) else {
        return;
    };
    let entries = sets.entry(key).or_default();
    if !entries.iter().any(|entry| entry.itag == rep.itag) {
        entries.push(rep);
    }
}

/// The representation of `stream`, or None when the stream has no usable
/// URL, byte ranges, bitrate, MIME type or codec.
fn representation(stream: &PipedStream, proxy_base: &str) -> Option<(SetKey, Representation)> {
    // Defense in depth on top of `proxy_streams`: only a relative path under
    // `/proxy/` or an absolute URL under the configured public proxy base is
    // usable, so the manifest can never point a browser directly at an
    // upstream host (other hosts, javascript:, data:, bare hostnames).
    let url = stream.url.as_deref()?;
    if !is_proxy_url(url, proxy_base) {
        return None;
    }
    if stream.bitrate <= 0 || stream.init_start > stream.init_end {
        return None;
    }
    // Unknown ranges arrive as -1 (segmented formats YouTube serves
    // without a byte index); an MPD with indexRange="-1--1" stalls Shaka.
    if stream.index_start > stream.index_end || stream.init_start < 0 || stream.index_start < 0 {
        return None;
    }
    let codecs = stream.codec.clone()?;
    let mime = stream.mime_type.clone()?;
    let base_mime = mime
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_string();
    if !["video/mp4", "video/webm", "audio/mp4", "audio/webm"].contains(&base_mime.as_str()) {
        return None;
    }
    let family = codec_family(&codecs).to_string();
    let lang = stream
        .audio_track_locale
        .as_deref()
        .filter(|locale| !locale.is_empty())
        .map(str::to_string);
    // Same rule as the audio download: no track type, or "original".
    let rank = if stream
        .audio_track_type
        .as_deref()
        .is_none_or(|kind| kind.eq_ignore_ascii_case("original"))
    {
        MAIN_TRACK
    } else {
        OTHER_TRACK
    };
    let track = stream
        .audio_track_id
        .clone()
        .or_else(|| lang.clone())
        .unwrap_or_default();
    Some((
        (rank, base_mime, family, track),
        Representation {
            itag: stream.itag,
            codecs,
            bandwidth: i64::from(stream.bitrate),
            width: (stream.width > 0).then_some(stream.width),
            height: (stream.height > 0).then_some(stream.height),
            frame_rate: (stream.fps > 0).then_some(stream.fps),
            lang,
            url: url.to_string(),
            init_range: (stream.init_start, stream.init_end),
            index_range: (stream.index_start, stream.index_end),
        },
    ))
}

/// Whether `url` points at the local proxy: a relative path under `/proxy/`
/// (a leading `//` does not count) or an absolute URL under the configured
/// public proxy base.
fn is_proxy_url(url: &str, proxy_base: &str) -> bool {
    url.starts_with("/proxy/") || url.starts_with(proxy_base)
}

/// The codec family of `codecs`: the part before the first dot (for example
/// "av01" of "av01.0.05M.08"), or the whole string when it has no dot.
fn codec_family(codecs: &str) -> &str {
    codecs.split('.').next().unwrap_or(codecs)
}

/// One `<Representation>` element, every dynamic value XML-escaped.
fn representation_xml(rep: &Representation, content_type: &str) -> String {
    let mut attrs = format!(
        " id=\"{}\" codecs=\"{}\" bandwidth=\"{}\"",
        rep.itag,
        xml_escape(&rep.codecs),
        rep.bandwidth
    );
    if let Some(width) = rep.width {
        attrs.push_str(&format!(" width=\"{width}\""));
    }
    if let Some(height) = rep.height {
        attrs.push_str(&format!(" height=\"{height}\""));
    }
    if let Some(frame_rate) = rep.frame_rate {
        attrs.push_str(&format!(" frameRate=\"{frame_rate}\""));
    }
    let mut xml = format!("<Representation{attrs}>");
    if content_type == "audio" {
        // The model carries no channel count; DASH defaults to stereo. The
        // MPD schema places AudioChannelConfiguration before BaseURL.
        xml.push_str(
            "<AudioChannelConfiguration \
             schemeIdUri=\"urn:mpeg:dash:23003:3:audio_channel_configuration:2011\" \
             value=\"2\"/>",
        );
    }
    xml.push_str(&format!("<BaseURL>{}</BaseURL>", xml_escape(&rep.url)));
    xml.push_str(&format!(
        "<SegmentBase indexRange=\"{}-{}\"><Initialization range=\"{}-{}\"/></SegmentBase>",
        rep.index_range.0, rep.index_range.1, rep.init_range.0, rep.init_range.1
    ));
    xml.push_str("</Representation>");
    xml
}

/// Escapes the five XML metacharacters in `value` for attributes and text.
pub(crate) fn xml_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    push_xml_escaped(&mut out, value);
    out
}

/// [`xml_escape`], appended to `out`.
pub(crate) fn push_xml_escaped(out: &mut String, value: &str) {
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
}

#[cfg(test)]
#[path = "dash_manifest_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "dash_manifest_wait_tests.rs"]
mod wait_tests;
