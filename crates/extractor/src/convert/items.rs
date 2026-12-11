use model::streams::{ChapterSegment, ItemAccess, StreamItem};
use rustypipe::model::{Chapter, VideoItem};

use super::{dates, piped_streams};

/// Builds a [`StreamItem`] from a rustypipe [`VideoItem`].
pub fn stream_item_from_video_item(item: &VideoItem) -> StreamItem {
    let channel = item.channel.as_ref();
    StreamItem {
        url: Some(format!("/watch?v={}", item.id)),
        r#type: Some("stream".to_owned()),
        title: Some(item.name.clone()),
        thumbnail: piped_streams::best_thumbnail(&item.thumbnail),
        uploader_name: channel.map(|c| c.name.clone()),
        uploader_url: channel.map(|c| format!("/channel/{}", c.id)),
        uploader_avatar: channel.and_then(|c| piped_streams::best_thumbnail(&c.avatar)),
        uploaded_date: item.publish_date_txt.clone(),
        short_description: item.short_description.clone(),
        duration: item.duration.map_or(-1, |seconds| seconds as i64),
        views: item.view_count.map_or(-1, |count| count as i64),
        uploaded: item.publish_date.map_or(-1, dates::date_to_millis),
        uploader_verified: channel.is_some_and(|c| c.verification.verified()),
        is_short: item.is_short,
        is_live: item.is_live,
        access: if item.is_members_only {
            ItemAccess::MembersOnly
        } else {
            ItemAccess::Open
        },
    }
}

/// Builds a [`ChapterSegment`] from a rustypipe [`Chapter`].
pub fn chapter_from(chapter: &Chapter) -> ChapterSegment {
    ChapterSegment {
        title: Some(chapter.name.clone()),
        image: piped_streams::best_thumbnail(&chapter.thumbnail),
        start: chapter.position as i32,
    }
}
