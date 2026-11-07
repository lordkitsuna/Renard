//! Fetches YouTube Music search pages through rustypipe.

use model::music_search::MusicSearchKind;
use model::search::{ContentItem, SearchResult};
use rustypipe::client::RustyPipe;
use rustypipe::model::paginator::{ContinuationEndpoint, Paginator};
use rustypipe::model::{AlbumItem, ArtistItem, MusicPlaylistItem, TrackItem};

use crate::extract_error::ExtractError;
use crate::music_search;
use crate::rusty_pipe_extractor::map_error;
use crate::search_convert;

/// Fetches the first page of a music search for `query` of the given `kind`.
pub(crate) async fn search(
    client: &RustyPipe,
    query: &str,
    kind: MusicSearchKind,
) -> Result<SearchResult, ExtractError> {
    match kind {
        MusicSearchKind::Songs | MusicSearchKind::Videos => {
            let is_song = matches!(kind, MusicSearchKind::Songs);
            let result = if is_song {
                client.query().music_search_tracks(query).await
            } else {
                client.query().music_search_videos(query).await
            };
            let result = result.map_err(map_error)?;
            let items: Vec<ContentItem> = result
                .items
                .items
                .iter()
                .map(|item| {
                    ContentItem::Stream(music_search::track_item_to_stream_item(item, is_song))
                })
                .collect();
            Ok(page(kind, items, &result.items, result.corrected_query))
        }
        MusicSearchKind::Albums => {
            let result = client
                .query()
                .music_search_albums(query)
                .await
                .map_err(map_error)?;
            let items: Vec<ContentItem> = result
                .items
                .items
                .iter()
                .filter_map(|item| {
                    music_search::album_item_to_playlist_item(item).map(ContentItem::Playlist)
                })
                .collect();
            Ok(page(kind, items, &result.items, result.corrected_query))
        }
        MusicSearchKind::Playlists => {
            let result = client
                .query()
                .music_search_playlists(query, false)
                .await
                .map_err(map_error)?;
            let items: Vec<ContentItem> = result
                .items
                .items
                .iter()
                .map(|item| {
                    ContentItem::Playlist(music_search::music_playlist_item_to_playlist_item(item))
                })
                .collect();
            Ok(page(kind, items, &result.items, result.corrected_query))
        }
        MusicSearchKind::Artists => {
            let result = client
                .query()
                .music_search_artists(query)
                .await
                .map_err(map_error)?;
            let items: Vec<ContentItem> = result
                .items
                .items
                .iter()
                .map(|item| ContentItem::Channel(music_search::artist_item_to_channel_item(item)))
                .collect();
            Ok(page(kind, items, &result.items, result.corrected_query))
        }
    }
}

/// Fetches the next music search page encoded in the token `nextpage`.
pub(crate) async fn next(client: &RustyPipe, nextpage: &str) -> Result<SearchResult, ExtractError> {
    let (kind, ctoken, visitor_data) = search_convert::decode_music_next(nextpage)?;
    let is_song = matches!(kind, MusicSearchKind::Songs);
    let page = match kind {
        MusicSearchKind::Songs | MusicSearchKind::Videos => {
            let paginator = client
                .query()
                .continuation::<TrackItem, _>(
                    ctoken,
                    ContinuationEndpoint::MusicSearch,
                    visitor_data.as_deref(),
                )
                .await
                .map_err(map_error)?;
            let items: Vec<ContentItem> = paginator
                .items
                .iter()
                .map(|item| {
                    ContentItem::Stream(music_search::track_item_to_stream_item(item, is_song))
                })
                .collect();
            page(kind, items, &paginator, None)
        }
        MusicSearchKind::Albums => {
            let paginator = client
                .query()
                .continuation::<AlbumItem, _>(
                    ctoken,
                    ContinuationEndpoint::MusicSearch,
                    visitor_data.as_deref(),
                )
                .await
                .map_err(map_error)?;
            let items: Vec<ContentItem> = paginator
                .items
                .iter()
                .filter_map(|item| {
                    music_search::album_item_to_playlist_item(item).map(ContentItem::Playlist)
                })
                .collect();
            page(kind, items, &paginator, None)
        }
        MusicSearchKind::Playlists => {
            let paginator = client
                .query()
                .continuation::<MusicPlaylistItem, _>(
                    ctoken,
                    ContinuationEndpoint::MusicSearch,
                    visitor_data.as_deref(),
                )
                .await
                .map_err(map_error)?;
            let items: Vec<ContentItem> = paginator
                .items
                .iter()
                .map(|item| {
                    ContentItem::Playlist(music_search::music_playlist_item_to_playlist_item(item))
                })
                .collect();
            page(kind, items, &paginator, None)
        }
        MusicSearchKind::Artists => {
            let paginator = client
                .query()
                .continuation::<ArtistItem, _>(
                    ctoken,
                    ContinuationEndpoint::MusicSearch,
                    visitor_data.as_deref(),
                )
                .await
                .map_err(map_error)?;
            let items: Vec<ContentItem> = paginator
                .items
                .iter()
                .map(|item| ContentItem::Channel(music_search::artist_item_to_channel_item(item)))
                .collect();
            page(kind, items, &paginator, None)
        }
    };
    Ok(page)
}

/// Builds a search result page from the converted items, encoding the
/// next-page token from the paginator's continuation data.
fn page<T>(
    kind: MusicSearchKind,
    items: Vec<ContentItem>,
    paginator: &Paginator<T>,
    corrected_query: Option<String>,
) -> SearchResult {
    let nextpage = paginator.ctoken.as_ref().map(|ctoken| {
        search_convert::encode_music_next(kind, ctoken, paginator.visitor_data.as_deref())
    });
    let corrected = corrected_query.is_some();
    SearchResult {
        items,
        nextpage,
        suggestion: corrected_query,
        corrected,
    }
}
