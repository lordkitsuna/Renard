use super::*;

fn audio(itag: i32, mime: &str, bitrate: i32, track: Option<&str>) -> PipedStream {
    PipedStream {
        url: Some(format!(
            "https://rr1---sn-x.googlevideo.com/videoplayback?itag={itag}"
        )),
        mime_type: Some(mime.to_owned()),
        itag,
        bitrate,
        content_length: 1_000_000,
        audio_track_type: track.map(str::to_owned),
        ..PipedStream::default()
    }
}

#[test]
fn the_default_is_the_best_original_aac() {
    let streams = vec![
        audio(251, "audio/webm; codecs=\"opus\"", 160_000, None),
        audio(140, "audio/mp4; codecs=\"mp4a.40.2\"", 128_000, None),
        audio(139, "audio/mp4; codecs=\"mp4a.40.5\"", 48_000, None),
    ];
    assert_eq!(choose_audio(&streams, None).map(|s| s.itag), Some(140));
}

#[test]
fn dubbed_tracks_lose_to_the_original() {
    let streams = vec![
        audio(140, "audio/mp4", 128_000, Some("dubbed")),
        audio(141, "audio/mp4", 64_000, Some("original")),
    ];
    assert_eq!(choose_audio(&streams, None).map(|s| s.itag), Some(141));
}

#[test]
fn without_aac_the_best_original_stream_is_taken() {
    let streams = vec![
        audio(250, "audio/webm", 70_000, None),
        audio(251, "audio/webm", 160_000, None),
    ];
    assert_eq!(choose_audio(&streams, None).map(|s| s.itag), Some(251));
}

#[test]
fn an_itag_picks_exactly_that_stream() {
    let streams = vec![
        audio(140, "audio/mp4", 128_000, None),
        audio(251, "audio/webm", 1, None),
    ];
    assert_eq!(choose_audio(&streams, Some(251)).map(|s| s.itag), Some(251));
    assert!(choose_audio(&streams, Some(999)).is_none());
}

#[test]
fn streams_without_size_or_url_are_skipped() {
    let mut no_size = audio(140, "audio/mp4", 128_000, None);
    no_size.content_length = -1;
    let mut no_url = audio(141, "audio/mp4", 256_000, None);
    no_url.url = None;
    assert!(choose_audio(&[no_size.clone(), no_url], None).is_none());
    assert!(choose_audio(&[no_size], Some(140)).is_none());
}

#[test]
fn extensions_follow_the_mime_type() {
    assert_eq!(audio_extension("audio/mp4; codecs=\"mp4a.40.2\""), "m4a");
    assert_eq!(audio_extension("audio/webm; codecs=\"opus\""), "webm");
    assert_eq!(audio_extension("video/mp4"), "audio");
}

#[test]
fn file_names_are_safe() {
    assert_eq!(file_stem("AC/DC: Back in Black?"), "AC_DC_ Back in Black_");
    assert_eq!(file_stem("  ..hidden  \n name.. "), "hidden name");
    assert_eq!(file_stem(""), "audio");
    assert_eq!(file_stem("\u{0}\u{1}"), "__");
    assert_eq!(file_stem(&"x".repeat(500)).chars().count(), 120);
}

#[test]
fn the_disposition_has_an_ascii_and_a_utf8_name() {
    assert_eq!(
        content_disposition("Café 100%", "m4a"),
        "attachment; filename=\"Caf_ 100_.m4a\"; filename*=UTF-8''Caf%C3%A9%20100%25.m4a"
    );
}

#[test]
fn ranges_resume_and_refuse() {
    assert_eq!(requested_range(None, 100), Ok(None));
    assert_eq!(requested_range(Some("bytes=10-"), 100), Ok(Some((10, 99))));
    assert_eq!(
        requested_range(Some("bytes=10-19"), 100),
        Ok(Some((10, 19)))
    );
    assert_eq!(
        requested_range(Some("bytes=90-500"), 100),
        Ok(Some((90, 99)))
    );
    for bad in [
        "bytes=100-",
        "bytes=20-10",
        "bytes=0-1,5-6",
        "items=0-1",
        "bytes=-5",
        "bytes=x-",
    ] {
        assert_eq!(
            requested_range(Some(bad), 100),
            Err(UnsatisfiableRange),
            "{bad}"
        );
    }
}

#[test]
fn pieces_cover_the_range_exactly() {
    assert_eq!(chunk_ranges(0, 9, 4), vec![(0, 3), (4, 7), (8, 9)]);
    assert_eq!(chunk_ranges(5, 5, 4), vec![(5, 5)]);
    assert_eq!(chunk_ranges(0, 7, 4), vec![(0, 3), (4, 7)]);
}

#[test]
fn only_googlevideo_hosts_are_fetched() {
    assert!(upstream_ok(
        "https://rr1---sn-x.googlevideo.com/videoplayback?a=1"
    ));
    assert!(!upstream_ok(
        "http://rr1---sn-x.googlevideo.com/videoplayback"
    ));
    assert!(!upstream_ok("https://googlevideo.com.evil.example/x"));
    assert!(!upstream_ok("https://evil.example/?h=.googlevideo.com"));
}

/// A `\` or `@` in the authority must not hide another host behind a
/// googlevideo suffix (the client connects to the parsed host).
#[test]
fn a_disguised_host_is_not_fetched() {
    for disguised in [
        "https://evil.example\\@rr1---sn-x.googlevideo.com/videoplayback",
        "https://evil.example\\.googlevideo.com/videoplayback",
        "https://rr1---sn-x.googlevideo.com@evil.example/videoplayback",
    ] {
        assert!(!upstream_ok(disguised), "{disguised} is refused");
    }
}

/// decisions-d: a client address that already runs a download gets 429
/// with `Retry-After` (checked before anything is fetched), and its
/// running download keeps its slot.
#[test]
fn a_busy_client_address_waits_for_its_download() {
    let downloads = ClientSlots::new(crate::client_slots::DOWNLOADS_PER_CLIENT);
    let _running = downloads
        .try_acquire("addr:192.0.2.1")
        .expect("the first download gets the slot");
    let stream = audio(140, "audio/mp4", 128_000, None);
    let response = send_file(
        &stream,
        Some("title"),
        "m4a",
        &HeaderMap::new(),
        &downloads,
        "addr:192.0.2.1",
    )
    .expect("an answer");
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(
        response.headers().contains_key(header::RETRY_AFTER),
        "the 429 says when to retry"
    );
    assert_eq!(
        downloads.held_by("addr:192.0.2.1"),
        1,
        "the refused request took no slot"
    );
}

#[test]
fn pieces_use_the_range_parameter() {
    assert_eq!(
        piece_url("https://h.googlevideo.com/videoplayback?a=1", (0, 9)),
        "https://h.googlevideo.com/videoplayback?a=1&range=0-9"
    );
}
