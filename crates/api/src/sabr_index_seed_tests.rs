use std::collections::HashMap;

use model::streams::PipedStream;
use model::streams::Streams;
use sabr::FormatDescription;
use sabr::FormatId;
use sabr::FormatKey;

use super::IndexSeed;
use super::SABR_INDEX_SEED_TIMEOUT;
use super::fetch_all;
use super::index_seeds;
use super::seed_urls;
use super::upstream_allowed;

fn stream(itag: i32, init_end: i32, index_start: i32, index_end: i32) -> PipedStream {
    PipedStream {
        itag,
        init_start: 0,
        init_end,
        index_start,
        index_end,
        ..Default::default()
    }
}

fn described(itag: i32) -> FormatDescription {
    FormatDescription {
        key: FormatKey {
            itag,
            last_modified: 17,
        },
        xtags: "xt".to_string(),
        mime_type: None,
        bitrate_bps: None,
        has_init: false,
        init_segment: None,
        timeline: Vec::new(),
    }
}

#[test]
fn seeds_every_format_with_a_url_and_an_index_behind_the_init() {
    let streams = Streams {
        video_streams: vec![stream(248, 219, 220, 874)],
        audio_streams: vec![stream(251, 258, 259, 900)],
        ..Streams::default()
    };
    let urls = HashMap::from([
        (248, "https://v.invalid/248".to_string()),
        (251, "https://v.invalid/251".to_string()),
    ]);
    let seeds = index_seeds(&streams, &[described(248), described(251)], &urls);
    assert_eq!(
        seeds,
        vec![
            IndexSeed {
                format: FormatId {
                    itag: 248,
                    last_modified: 17,
                    xtags: "xt".to_string(),
                },
                url: "https://v.invalid/248".to_string(),
                init_len: 220,
                index_end: 874,
            },
            IndexSeed {
                format: FormatId {
                    itag: 251,
                    last_modified: 17,
                    xtags: "xt".to_string(),
                },
                url: "https://v.invalid/251".to_string(),
                init_len: 259,
                index_end: 900,
            },
        ],
        "one seed per format, the init length and the index end from the player"
    );
}

#[test]
fn skips_formats_without_url_metadata_or_a_usable_index() {
    let streams = Streams {
        video_streams: vec![
            // No URL below.
            stream(137, 700, 701, 1200),
            // Index not behind the init.
            stream(247, 219, 0, 0),
            // Init not at byte 0.
            PipedStream {
                init_start: 5,
                ..stream(244, 219, 220, 800)
            },
        ],
        ..Streams::default()
    };
    let urls = HashMap::from([
        (247, "https://v.invalid/247".to_string()),
        (244, "https://v.invalid/244".to_string()),
        (313, "https://v.invalid/313".to_string()),
    ]);
    let formats = [
        described(137),
        described(247),
        described(244),
        // In the stream but not in the player metadata.
        described(313),
    ];
    let seeds = index_seeds(&streams, &formats, &urls);
    assert!(seeds.is_empty(), "nothing is seedable: {seeds:?}");
}

fn with_url(itag: i32, last_modified: Option<&str>, url: Option<&str>) -> PipedStream {
    PipedStream {
        itag,
        last_modified: last_modified.map(str::to_string),
        url: url.map(str::to_string),
        ..Default::default()
    }
}

#[test]
fn seed_urls_prefer_the_fresh_url_then_the_same_file_from_the_plain_answer() {
    let fresh = Streams {
        video_streams: vec![
            with_url(1, Some("10"), None),
            with_url(2, Some("20"), None),
            with_url(3, Some("30"), None),
            with_url(4, None, None),
        ],
        audio_streams: vec![with_url(5, Some("50"), None), with_url(6, Some("60"), None)],
        ..Default::default()
    };
    let fresh_urls = HashMap::from([(1, "fresh-1".to_string())]);
    let plain = Streams {
        video_streams: vec![
            with_url(1, Some("10"), Some("plain-1")),
            with_url(2, Some("20"), Some("plain-2")),
            // Another encode of itag 3: its byte ranges differ.
            with_url(3, Some("31"), Some("plain-3")),
            // No last-modified on either side: never assumed equal.
            with_url(4, None, Some("plain-4")),
        ],
        audio_streams: vec![
            with_url(5, Some("50"), Some("")),
            with_url(6, Some("60"), Some("plain-6")),
        ],
        ..Default::default()
    };
    let urls = seed_urls(&fresh, &fresh_urls, Some(&plain));
    let expected = HashMap::from([
        (1, "fresh-1".to_string()),
        (2, "plain-2".to_string()),
        (6, "plain-6".to_string()),
    ]);
    assert_eq!(urls, expected);
    assert_eq!(
        seed_urls(&fresh, &fresh_urls, None),
        HashMap::from([(1, "fresh-1".to_string())]),
        "without a plain answer only the fresh URLs remain"
    );
}

fn seed(itag: i32) -> IndexSeed {
    IndexSeed {
        format: FormatId {
            itag,
            last_modified: 17,
            xtags: String::new(),
        },
        url: format!("https://v.invalid/{itag}"),
        init_len: 10,
        index_end: 20,
    }
}

/// fix-seed-timeout: one slow fetch used to drop every finished seed (one
/// timeout over all of them); now only the slow one is left out, and the
/// seeding still ends by the timeout.
#[tokio::test(start_paused = true)]
async fn a_slow_seed_leaves_out_only_itself() {
    let started = tokio::time::Instant::now();
    let fetched = fetch_all(vec![seed(248), seed(251), seed(140)], |seed| {
        let slow = seed.format.itag == 251;
        async move {
            if slow {
                tokio::time::sleep(SABR_INDEX_SEED_TIMEOUT * 2).await;
            }
            Some(bytes::Bytes::from_static(b"init+index"))
        }
    })
    .await;
    let itags: Vec<i32> = fetched.iter().map(|(seed, _)| seed.format.itag).collect();
    assert_eq!(itags, vec![248, 140], "the finished seeds are kept");
    assert!(
        started.elapsed() <= SABR_INDEX_SEED_TIMEOUT + std::time::Duration::from_millis(10),
        "and the seeding ends by the timeout"
    );
}

/// The seed and init-fallback GETs reach only YouTube's hosts over https
/// (the URLs come from YouTube's answer).
#[test]
fn only_allowed_upstream_hosts_are_fetched() {
    assert!(upstream_allowed(
        "https://rr1---sn-abc.googlevideo.com/videoplayback?itag=140"
    ));
    for bad in [
        "http://rr1---sn-abc.googlevideo.com/videoplayback",
        "https://example.org/videoplayback",
        "https://googlevideo.com.example.org/x",
        "https://127.0.0.1/videoplayback",
        "not a url",
    ] {
        assert!(!upstream_allowed(bad), "{bad} is refused");
    }
}

#[test]
fn a_dubbed_track_never_lends_its_ranges_or_url_to_the_original() {
    let track = |kind: &str, init_end: i32, url: &str| PipedStream {
        audio_track_type: Some(kind.to_string()),
        xtags: Some(format!("lang={kind}")),
        url: Some(url.to_string()),
        last_modified: Some("17".to_string()),
        ..stream(140, init_end, init_end + 1, init_end + 50)
    };
    // The dub comes first: an itag-only lookup would pick it.
    let fresh = Streams {
        audio_streams: vec![track("dubbed", 900, ""), track("original", 700, "")],
        ..Default::default()
    };
    let plain = Streams {
        audio_streams: vec![
            track("dubbed", 900, "plain-dub"),
            track("original", 700, "plain-original"),
        ],
        ..Default::default()
    };
    let urls = seed_urls(&fresh, &HashMap::new(), Some(&plain));
    assert_eq!(
        urls.get(&140).map(String::as_str),
        Some("plain-original"),
        "the original track's file, not the dub's"
    );
    let seeds = index_seeds(&fresh, &[described(140)], &urls);
    assert_eq!(seeds.len(), 1, "one seed for the requested format");
    assert_eq!(
        seeds[0].init_len, 701,
        "the original track's init range, not the dub's"
    );
}
