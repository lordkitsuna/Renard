use model::streams::{PipedStream, Streams};

use super::*;

fn stream(url: &str) -> PipedStream {
    PipedStream {
        url: Some(url.to_owned()),
        ..PipedStream::default()
    }
}

fn answer(urls: &[&str]) -> Streams {
    Streams {
        audio_streams: urls.iter().map(|url| stream(url)).collect(),
        ..Streams::default()
    }
}

#[test]
fn the_first_link_to_die_decides() {
    let streams = Streams {
        video_streams: vec![stream(
            "https://r1.googlevideo.com/videoplayback?itag=137&expire=2000&ei=x",
        )],
        audio_streams: vec![stream(
            "https://r1.googlevideo.com/videoplayback?expire=1500&itag=140",
        )],
        ..Streams::default()
    };
    assert_eq!(links_expire_at(&streams), Some(1500));
}

#[test]
fn links_must_outlive_the_margin() {
    let streams = answer(&["https://r1.googlevideo.com/videoplayback?expire=10000"]);
    assert!(links_alive(&streams, 10_000 - LINK_MARGIN_SECS - 1));
    assert!(!links_alive(&streams, 10_000 - LINK_MARGIN_SECS));
    assert!(!links_alive(&streams, 20_000), "long dead");
}

#[test]
fn an_answer_without_an_expiry_counts_as_alive() {
    assert!(links_alive(&Streams::default(), u64::MAX / 2));
    // SABR-only formats keep an empty URL; a live HLS manifest names its
    // expiry in the path, not the query.
    let streams = Streams {
        hls: Some(
            "https://manifest.googlevideo.com/api/manifest/hls_variant/expire/1/x".to_owned(),
        ),
        ..answer(&["", "https://r1.googlevideo.com/videoplayback?itag=140"])
    };
    assert_eq!(links_expire_at(&streams), None);
    assert!(links_alive(&streams, 100));
}

#[test]
fn garbage_expiry_values_are_ignored() {
    let streams = answer(&[
        "https://r1.googlevideo.com/videoplayback?expire=soon",
        "https://r1.googlevideo.com/videoplayback?xexpire=5&expire=900",
    ]);
    assert_eq!(links_expire_at(&streams), Some(900));
}
