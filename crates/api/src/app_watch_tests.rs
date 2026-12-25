use model::VideoId;
use model::streams::{PipedStream, StreamItem, Streams};

use super::{Extras, bundle, chat, media, up_next};

const ID: &str = "dQw4w9WgXcQ";
const PUBLIC: &str = "https://rp.example";

fn with_plain_streams() -> Streams {
    Streams {
        video_streams: vec![PipedStream::default()],
        ..Streams::default()
    }
}

#[test]
fn a_video_plays_from_the_manifest_with_a_plain_fallback() {
    let found = media(&with_plain_streams(), "video", ID, PUBLIC).expect("playable");
    assert_eq!(found.r#type, "dash");
    assert_eq!(found.url, "https://rp.example/x/dash/dQw4w9WgXcQ.mpd");
    assert_eq!(
        found.fallback_url.as_deref(),
        Some("https://rp.example/x/dash/dQw4w9WgXcQ.mpd?plain=1")
    );
}

#[test]
fn live_and_hls_only_videos_play_hls() {
    let hls = Some("https://rp.example/proxy/a.m3u8".to_owned());
    let live = Streams {
        livestream: true,
        hls: hls.clone(),
        ..with_plain_streams()
    };
    let hls_only = Streams {
        hls: hls.clone(),
        ..Streams::default()
    };
    let sabr = Streams {
        hls,
        server_abr_streaming_url: Some("https://x.googlevideo.com/".to_owned()),
        ..Streams::default()
    };
    for (streams, expected) in [(live, "hls"), (hls_only, "hls"), (sabr, "dash")] {
        let found = media(&streams, "video", ID, PUBLIC).expect("playable");
        assert_eq!(found.r#type, expected, "{found:?}");
    }
    assert_eq!(media(&Streams::default(), "upcoming", ID, PUBLIC), None);
}

#[test]
fn chat_is_live_or_a_replay_or_absent() {
    let live = Streams {
        livestream: true,
        ..Streams::default()
    };
    let ended = Streams {
        was_live: true,
        ..Streams::default()
    };
    let kind = |streams: &Streams| chat(streams, ID, PUBLIC).map(|chat| chat.r#type);
    assert_eq!(kind(&live), Some("live"));
    assert_eq!(kind(&ended), Some("replay"));
    assert_eq!(kind(&Streams::default()), None);
}

#[test]
fn up_next_is_the_first_other_related_video() {
    let item = |url: &str| StreamItem {
        url: Some(url.to_owned()),
        ..StreamItem::default()
    };
    let related = [
        item("/playlist?list=PL1"),
        item("/watch?v=dQw4w9WgXcQ"),
        item("/watch?v=9bBRJM7ZaaU&t=5"),
    ];
    assert_eq!(up_next(&related, ID).as_deref(), Some("9bBRJM7ZaaU"));
    assert_eq!(up_next(&related[..2], ID), None);
}

#[test]
fn dislikes_are_only_estimated_when_unknown() {
    let id = VideoId::try_new(ID).expect("a valid id");
    let dislikes = |known: i64, rating: Option<f64>| {
        let streams = Streams {
            likes: 100,
            dislikes: known,
            ..Streams::default()
        };
        let extras = Extras {
            rating,
            ..Extras::default()
        };
        bundle(streams, extras, &id, None, PUBLIC).dislikes
    };
    assert_eq!(dislikes(7, Some(3.0)), 7);
    assert_eq!(dislikes(-1, None), -1);
    assert!(dislikes(-1, Some(3.0)) > 0);
}
