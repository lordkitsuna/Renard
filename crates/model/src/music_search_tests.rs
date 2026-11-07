use crate::music_search::MusicSearchKind;

#[test]
fn from_filter_round_trips_every_kind() {
    for kind in [
        MusicSearchKind::Songs,
        MusicSearchKind::Videos,
        MusicSearchKind::Albums,
        MusicSearchKind::Playlists,
        MusicSearchKind::Artists,
    ] {
        assert_eq!(MusicSearchKind::from_filter(kind.as_filter()), Some(kind));
    }
}

#[test]
fn from_filter_rejects_non_music_filters() {
    assert_eq!(MusicSearchKind::from_filter("videos"), None);
    assert_eq!(MusicSearchKind::from_filter(""), None);
}
