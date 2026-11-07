//! Unit tests for the search next-page tokens (search_convert/next_page.rs).

use super::*;

fn round_trip(kind: MusicSearchKind, visitor_data: Option<&str>) {
    let token = encode_music_next(kind, "ct", visitor_data);
    let (decoded_kind, ctoken, visitor) = decode_music_next(&token).expect("token decodes");
    assert_eq!(decoded_kind, kind, "kind round-trips");
    assert_eq!(ctoken, "ct", "ctoken round-trips");
    assert_eq!(visitor.as_deref(), visitor_data, "visitor data round-trips");
}

#[test]
fn music_token_round_trips_each_kind() {
    let kinds = [
        MusicSearchKind::Songs,
        MusicSearchKind::Videos,
        MusicSearchKind::Albums,
        MusicSearchKind::Playlists,
        MusicSearchKind::Artists,
    ];
    for kind in kinds {
        round_trip(kind, Some("vd"));
        round_trip(kind, None);
    }
}

#[test]
fn music_token_rejects_unknown_kind() {
    let token = r#"{"kind":"bogus","ctoken":"ct","visitor_data":null}"#;
    assert!(decode_music_next(token).is_err(), "unknown kind rejected");
}

#[test]
fn music_token_rejects_garbled_and_search_tokens() {
    assert!(
        decode_music_next("not json").is_err(),
        "garbled token rejected"
    );
    let search_token = r#"{"ctoken":"abc","endpoint":"Search","visitor_data":null}"#;
    assert!(
        decode_music_next(search_token).is_err(),
        "search token rejected by the music decoder"
    );
}

#[test]
fn search_decoder_rejects_music_token() {
    let token = encode_music_next(MusicSearchKind::Songs, "ct", None);
    assert!(
        decode_next(&token).is_err(),
        "music token rejected by the search decoder"
    );
}
