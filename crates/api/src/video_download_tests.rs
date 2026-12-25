//! Unit tests of the list of downloadable formats.

use model::streams::PipedStream;

use super::{Format, videos};

fn stream(itag: i32, height: i32, fps: i32) -> PipedStream {
    PipedStream {
        url: Some("https://r1.googlevideo.com/videoplayback?x=1".to_owned()),
        mime_type: Some("video/mp4".to_owned()),
        codec: Some("avc1.640028".to_owned()),
        video_only: true,
        itag,
        bitrate: 1_000,
        width: height * 16 / 9,
        height,
        fps,
        content_length: 5_000,
        ..Default::default()
    }
}

#[test]
fn the_largest_picture_comes_first() {
    let listed = videos(&[stream(1, 360, 30), stream(2, 1080, 30), stream(3, 1080, 60)]);
    let itags: Vec<i32> = listed.iter().map(|format| format.itag).collect();
    assert_eq!(itags, [3, 2, 1]);
}

#[test]
fn only_files_that_can_be_sent_are_listed() {
    let unsized_stream = PipedStream {
        content_length: -1,
        ..stream(1, 360, 30)
    };
    let without_url = PipedStream {
        url: None,
        ..stream(2, 360, 30)
    };
    let with_sound = PipedStream {
        video_only: false,
        ..stream(3, 360, 30)
    };
    assert_eq!(videos(&[unsized_stream, without_url, with_sound]), []);
}

#[test]
fn a_format_says_what_a_player_needs() {
    let expected = Format {
        itag: 1,
        mime_type: "video/mp4; codecs=\"avc1.640028\"".to_owned(),
        bitrate: Some(1_000),
        size: 5_000,
        width: Some(1920),
        height: Some(1080),
        fps: None,
    };
    assert_eq!(Format::of(&stream(1, 1080, 0)), expected);
}
