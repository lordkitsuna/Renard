use model::streams::AdBreak;
use model::streams::Streams;
use model::streams::WatchReportUrls;
use rustypipe::model::richtext::ToHtml;
use rustypipe::model::{VideoDetails, VideoPlayer};
use time::format_description::well_known::Rfc3339;

use super::{dates, items, piped_streams};

/// Builds a [`Streams`] from a rustypipe [`VideoPlayer`].
pub fn streams_from_player(player: &VideoPlayer) -> Streams {
    let details = &player.details;

    let mut video_streams =
        Vec::with_capacity(player.video_only_streams.len() + player.video_streams.len());
    for stream in &player.video_only_streams {
        video_streams.push(piped_streams::piped_stream_from_video(stream, true));
    }
    for stream in &player.video_streams {
        video_streams.push(piped_streams::piped_stream_from_video(stream, false));
    }

    let mut audio_streams = Vec::with_capacity(player.audio_streams.len());
    for stream in &player.audio_streams {
        audio_streams.push(piped_streams::piped_stream_from_audio(stream));
    }

    let mut tags = Vec::with_capacity(details.keywords.len());
    for keyword in &details.keywords {
        tags.push(Some(keyword.clone()));
    }

    let mut subtitles = Vec::with_capacity(player.subtitles.len());
    for subtitle in &player.subtitles {
        subtitles.push(piped_streams::subtitle_from(subtitle));
    }

    let mut preview_frames = Vec::with_capacity(player.preview_frames.len());
    for frameset in &player.preview_frames {
        preview_frames.push(piped_streams::preview_frames_from(frameset));
    }

    Streams {
        title: details.name.clone(),
        description: details.description.clone(),
        upload_date: None,
        uploader: details.channel_name.clone(),
        uploader_url: Some(format!("/channel/{}", details.channel_id)),
        uploader_avatar: None,
        thumbnail_url: piped_streams::best_thumbnail(&details.thumbnail),
        hls: player.hls_manifest_url.clone(),
        dash: player.dash_manifest_url.clone(),
        lbry_id: None,
        category: None,
        license: None,
        visibility: None,
        tags,
        meta_info: Vec::new(),
        uploader_verified: false,
        duration: details.duration as i64,
        views: details.view_count.map_or(-1, |count| count as i64),
        likes: -1,
        dislikes: -1,
        uploader_subscriber_count: -1,
        uploaded: -1,
        audio_streams,
        video_streams,
        related_streams: Vec::new(),
        subtitles,
        livestream: details.is_live,
        proxy_url: None,
        chapters: Vec::new(),
        preview_frames,
        // SABR inputs from the player response. Secret and session-bound:
        // serde(skip) keeps them out of the Piped JSON (see model::streams).
        server_abr_streaming_url: player.server_abr_streaming_url.clone(),
        video_playback_ustreamer_config: player.video_playback_ustreamer_config.clone(),
        // The PO token never comes from the player response itself: it is
        // minted separately (botguard) by the SABR path when configured.
        po_token: None,
        watch_reports: player
            .playback_tracking
            .as_ref()
            .map(|tracking| WatchReportUrls {
                playback: tracking.playback_url.clone(),
                watchtime: tracking.watchtime_url.clone(),
                cpn: tracking.cpn.clone(),
            }),
        ad_break: if player.has_ad_slots {
            AdBreak::Scheduled
        } else {
            AdBreak::None
        },
        was_live: details.is_live_content,
        loudness_db: main_loudness(&player.audio_streams),
    }
}

/// The loudness of the main audio: the first stream of the default or
/// original track that reports one, else of any stream.
fn main_loudness(streams: &[rustypipe::model::AudioStream]) -> Option<f32> {
    let main = |stream: &&rustypipe::model::AudioStream| {
        stream.track.as_ref().is_none_or(|track| {
            track.is_default
                || matches!(
                    track.track_type,
                    Some(rustypipe::model::AudioTrackType::Original)
                )
        })
    };
    streams
        .iter()
        .filter(main)
        .find_map(|stream| stream.loudness_db)
        .or_else(|| streams.iter().find_map(|stream| stream.loudness_db))
        .filter(|db| db.is_finite())
}

/// Applies rustypipe [`VideoDetails`] onto the [`Streams`] built by
/// [`streams_from_player`]: description, dates, uploader info, related
/// streams and chapters.
///
/// Description links are kept as rustypipe produces them; rewriting them to
/// the proxy is a later step.
pub fn apply_details(streams: &mut Streams, details: &VideoDetails) {
    let channel = &details.channel;
    streams.description = Some(details.description.to_html());
    streams.likes = details.like_count.map_or(-1, |count| count as i64);
    streams.uploaded = details.publish_date.map_or(-1, dates::date_to_millis);
    streams.upload_date = details
        .publish_date
        .and_then(|date| date.format(&Rfc3339).ok())
        .or_else(|| details.publish_date_txt.clone());
    streams.uploader_verified = channel.verification.verified();
    streams.uploader_subscriber_count = channel.subscriber_count.map_or(-1, |count| count as i64);
    streams.uploader_avatar = piped_streams::best_thumbnail(&channel.avatar);
    streams.uploader = Some(channel.name.clone());
    streams.uploader_url = Some(format!("/channel/{}", channel.id));
    let mut related = Vec::with_capacity(details.recommended.items.len());
    for item in &details.recommended.items {
        related.push(items::stream_item_from_video_item(item));
    }
    streams.related_streams = related;
    let mut chapters = Vec::with_capacity(details.chapters.len());
    for chapter in &details.chapters {
        chapters.push(items::chapter_from(chapter));
    }
    streams.chapters = chapters;
}
