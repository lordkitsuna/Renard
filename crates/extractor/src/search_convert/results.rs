use model::search::SearchResult;
use rustypipe::model::YouTubeItem;
use rustypipe::model::paginator::Paginator;
use rustypipe::param::search_filter::ItemType;

use crate::search_convert::items::content_item;
use crate::search_convert::next_page::{ItemTypeToken, encode_next};

/// Builds a Piped [`SearchResult`] from a rustypipe search page, keeping only
/// the item type in `item_type` (`None` keeps everything).
pub fn search_result(
    paginator: &Paginator<YouTubeItem>,
    item_type: Option<ItemType>,
    corrected_query: Option<&str>,
    fallback_visitor_data: Option<&str>,
) -> SearchResult {
    let mut items = Vec::with_capacity(paginator.items.len());
    for item in &paginator.items {
        if matches_type(item, item_type) {
            items.push(content_item(item));
        }
    }
    SearchResult {
        items,
        nextpage: encode_next(
            paginator,
            item_type.map(ItemTypeToken::from_item_type),
            fallback_visitor_data,
        ),
        suggestion: corrected_query.map(str::to_owned),
        corrected: corrected_query.is_some(),
    }
}

/// Whether `item` is the requested type; every item passes when no type is
/// requested.
fn matches_type(item: &YouTubeItem, item_type: Option<ItemType>) -> bool {
    let Some(item_type) = item_type else {
        return true;
    };
    matches!(
        (item, item_type),
        (YouTubeItem::Video(_), ItemType::Video)
            | (YouTubeItem::Channel(_), ItemType::Channel)
            | (YouTubeItem::Playlist(_), ItemType::Playlist)
    )
}
