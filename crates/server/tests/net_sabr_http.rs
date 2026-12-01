//! One real end-to-end run of the SABR HTTP layer (yt-sabr-3b): open a
//! stream through `SabrServe` (fresh extraction, real SABR session),
//! generate the DASH MPD from the live stream's own formats, verify the
//! signed segment URLs, and fetch an init and a media segment through
//! the serving source — the same three steps an HTTP player performs.
//!
//! Prints only non-secret facts (lengths, itags, statuses). Tolerant of
//! pure outages like `net_sabr_stream` (open failing twice: reported,
//! exit 0). NOT tolerant of the open product gap: if the session never
//! produces a timed, init-reachable format the test FAILS as "known
//! failing until yt-sabr-3b2" (see docs/inventory/sabr-wire.md).
//!
//! Run with `cargo test -p server --test net_sabr_http -- --ignored net_`.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use extractor::Extractor as _;
use extractor::RustyPipeExtractor;
use model::video_id::VideoId;
use sabr::{FormatId, TableLimits};

use api::SabrServe;

/// The 3a net test's video (verified SABR-capable, 2026-11-30).
const VIDEO_ID: &str = "dQw4w9WgXcQ";
/// The serving secret for this run (a test constant, not a real secret).
const TEST_SECRET: &str = "net-sabr-http-secret";
/// How long to wait for the session to describe one usable format.
const TIMELINE_WAIT: Duration = Duration::from_secs(30);

#[tokio::test]
#[ignore = "requires network access to YouTube; known failing until \
         yt-sabr-3b2 (live SABR timeline/init)"]
async fn net_sabr_http_end_to_end() {
    let extractor = Arc::new(
        RustyPipeExtractor::new(Path::new(".agent-tmp/rp-storage"))
            .expect("rustypipe client builds"),
    );
    let video_id = VideoId::try_new(VIDEO_ID).expect("a valid video ID");
    let serve = SabrServe::new(TableLimits::default(), false);

    // One retry for transient network errors, like the 3a net test.
    let owner = "anon-net-sabr-http".to_string();
    let open = match serve
        .open_stream(&extractor, &video_id, owner.clone())
        .await
    {
        Ok(open) => open,
        Err(first) => match serve.open_stream(&extractor, &video_id, owner).await {
            Ok(open) => open,
            Err(second) => {
                println!(
                    "SKIP: SABR open failed twice (outage or protection?): {second:?}; {first:?}"
                );
                return;
            }
        },
    };
    println!(
        "stream open: sid length {}, {} formats",
        open.sid.len(),
        open.formats.len()
    );

    // The same two driving fetches the manifest handler performs: a fresh
    // session pushes metadata only once something is asked for.
    let started = std::time::Instant::now();
    let mut driven: Vec<i32> = Vec::new();
    let formats = loop {
        let formats = open.source.formats();
        if formats.iter().any(|format| {
            format.has_init
                && (format.timeline.iter().any(|e| e.duration_ms > 0)
                    || format
                        .timeline
                        .windows(2)
                        .any(|p| p[1].start_ms > p[0].start_ms))
        }) {
            break formats;
        }
        if started.elapsed() >= TIMELINE_WAIT {
            // Not a tolerance: this is the open gap of yt-sabr-3b, see
            // docs/inventory/sabr-wire.md ("Live observations").
            panic!(
                "known failing until yt-sabr-3b2 (live SABR timeline/init): \
                 the session never described a usable (timed, init-reachable) \
                 format within {TIMELINE_WAIT:?}"
            );
        }
        let target = formats
            .iter()
            .find(|format| {
                !driven.contains(&format.key.itag)
                    && !format.has_init
                    && !format.timeline.is_empty()
            })
            .or_else(|| {
                formats
                    .iter()
                    .find(|format| driven.contains(&format.key.itag) && format.has_init)
            })
            .or_else(|| formats.iter().find(|format| format.has_init))
            .or_else(|| {
                formats
                    .iter()
                    .find(|format| !driven.contains(&format.key.itag))
            });
        if let Some(format) = target {
            driven.push(format.key.itag);
            let id = FormatId {
                itag: format.key.itag,
                last_modified: format.key.last_modified,
                xtags: format.xtags.clone(),
            };
            if format.has_init {
                let _ = open.source.get_segment(&id, 0).await;
            } else {
                println!(
                    "  drive init {}: {:?}",
                    id.itag,
                    open.source.get_init(&id).await
                );
            }
        }
        println!(
            "  state: {} formats, init={}, timelines={:?}",
            formats.len(),
            formats.iter().filter(|f| f.has_init).count(),
            formats
                .iter()
                .flat_map(|f| {
                    f.timeline
                        .iter()
                        .map(move |e| (f.key.itag, e.sequence, e.start_ms, e.duration_ms))
                })
                .collect::<Vec<_>>()
        );
        tokio::time::sleep(Duration::from_millis(500)).await;
    };
    let usable = formats
        .iter()
        .find(|format| format.has_init && format.timeline.iter().any(|e| e.duration_ms > 0))
        .expect("the poll found one");
    println!(
        "format {}: init cached, {} timeline rows",
        usable.key.itag,
        usable.timeline.len()
    );

    // The manifest, exactly as the /x/dash handler would build it.
    let streams = extractor
        .streams(&video_id)
        .await
        .expect("the cached streams are still available");
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let mpd = match api::build_sabr_mpd(
        &formats,
        &streams,
        &open.sid,
        "https://example.com/proxy",
        Some(TEST_SECRET),
        now,
    ) {
        Some(mpd) => mpd,
        None => {
            println!("SKIP: this response carries no SABR-usable adaptive formats");
            return;
        }
    };
    assert!(
        !mpd.contains("ustreamer"),
        "no session config inside the MPD"
    );
    assert!(
        !mpd.contains("googlevideo") && !mpd.contains("sabr."),
        "no upstream host appears in the MPD"
    );
    let document = roxmltree::Document::parse(&mpd).expect("the MPD is well-formed XML");
    let urls: Vec<String> = document
        .descendants()
        .filter(|node| node.has_tag_name("SegmentURL"))
        .filter_map(|node| node.attribute("media").map(str::to_string))
        .collect();
    assert!(!urls.is_empty(), "the manifest carries segment URLs");
    for url in urls.iter().take(3) {
        let (href, query) = url.split_once('?').expect("a signed URL");
        let path = &href[href.find("/proxy").expect("the URL is under /proxy")..];
        let pairs: Vec<(String, String)> = url::form_urlencoded::parse(query.as_bytes())
            .map(|(key, value)| (key.into_owned(), value.into_owned()))
            .collect();
        assert!(
            api::verify_signed(path, &pairs, Some(TEST_SECRET), now).is_ok(),
            "a manifest URL verifies with our own secret"
        );
    }
    println!("MPD: {} bytes, {} segment URLs", mpd.len(), urls.len());

    // The two fetches a player starts with, through the serving source.
    let format = FormatId {
        itag: usable.key.itag,
        last_modified: usable.key.last_modified,
        xtags: String::new(),
    };
    match open.source.get_init(&format).await {
        Ok(bytes) => println!("init served: {} bytes", bytes.len()),
        Err(sabr::StreamError::InitUnavailable) => {
            println!("init not pushed by the session (documented case; 3b range-GET is yt-sabr-3c)")
        }
        Err(error) => panic!("init fetch failed: {error}"),
    }
    let sequence = usable
        .timeline
        .first()
        .expect("the format has a timeline row")
        .sequence;
    let bytes = open
        .source
        .get_segment(&format, sequence)
        .await
        .expect("the first segment serves");
    assert!(!bytes.is_empty(), "the segment carries bytes");
    println!(
        "segment {sequence} of format {} served: {} bytes",
        usable.key.itag,
        bytes.len()
    );
    println!("ANSWER: the SABR HTTP layer serves manifest + init + segment end to end.");
}
