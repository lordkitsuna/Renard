//! The `filter` values of `/search`: every name a Piped client can send, and
//! what our parser makes of it. The mapping each filter performs is documented
//! in `docs/inventory/api-routes.md`.

use std::str::FromStr;

use model::search::SearchFilter;

#[test]
fn every_piped_filter_name_parses_and_round_trips() {
    let cases = [
        ("all", SearchFilter::All),
        ("videos", SearchFilter::Videos),
        ("channels", SearchFilter::Channels),
        ("playlists", SearchFilter::Playlists),
        ("music_songs", SearchFilter::MusicSongs),
        ("music_videos", SearchFilter::MusicVideos),
        ("music_albums", SearchFilter::MusicAlbums),
        ("music_playlists", SearchFilter::MusicPlaylists),
        ("music_artists", SearchFilter::MusicArtists),
        ("streams", SearchFilter::Streams),
        ("shorts", SearchFilter::Shorts),
        ("films", SearchFilter::Films),
        ("shows", SearchFilter::Shows),
        ("podcasts", SearchFilter::Podcasts),
    ];
    for (name, expected) in cases {
        assert_eq!(
            SearchFilter::from_str(name).ok(),
            Some(expected),
            "{name} parses"
        );
        assert_eq!(expected.as_str(), name, "{name} round-trips");
    }
}

#[test]
fn unknown_filter_names_are_rejected_by_the_parser() {
    for name in ["nope", "", "ALL", "movies"] {
        assert!(
            SearchFilter::from_str(name).is_err(),
            "{name:?} is not a filter name"
        );
    }
}

#[test]
fn only_the_music_filters_are_music() {
    for filter in [
        SearchFilter::Streams,
        SearchFilter::Shorts,
        SearchFilter::Films,
        SearchFilter::Shows,
        SearchFilter::Podcasts,
        SearchFilter::All,
        SearchFilter::Videos,
    ] {
        assert!(
            !filter.is_music(),
            "{} is not a music filter",
            filter.as_str()
        );
    }
    assert!(
        SearchFilter::MusicAlbums.is_music(),
        "music_albums is a music filter"
    );
}
