//! Types for the `GET /streams/{videoId}` response.
//!
//! Mirrors the Java classes in
//! `reference/Piped-Backend/src/main/java/me/kavin/piped/utils/obj/`
//! (`Streams.java` et al.). The backend serializes with Jackson defaults:
//! field names verbatim (camelCase), nulls written as `null`.

use serde::{Deserialize, Serialize};

/// Whether YouTube scheduled an ad for a playback (`adSlots` in the
/// player response).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AdBreak {
    /// No ad slot (the usual answer, and every answer without the field).
    #[default]
    None,
    /// An ad slot: a web-client SABR session holds the video back for
    /// about the ad's length before its first media.
    Scheduled,
}

/// Response of `GET /streams/{videoId}`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Streams {
    /// Title of the video.
    pub title: Option<String>,
    /// Description of the video.
    pub description: Option<String>,
    /// Upload date in a human-readable form.
    pub upload_date: Option<String>,
    /// Name of the uploader.
    pub uploader: Option<String>,
    /// URL of the uploader's channel page.
    pub uploader_url: Option<String>,
    /// Thumbnail URL of the uploader.
    pub uploader_avatar: Option<String>,
    /// Thumbnail URL of the video.
    pub thumbnail_url: Option<String>,
    /// URL of the HLS (m3u8) master playlist.
    pub hls: Option<String>,
    /// URL of the DASH manifest.
    pub dash: Option<String>,
    /// LBRY ID of the video, if mirrored on LBRY.
    pub lbry_id: Option<String>,
    /// Category of the video.
    pub category: Option<String>,
    /// License of the video.
    pub license: Option<String>,
    /// Visibility of the video (e.g. "public", "unlisted").
    pub visibility: Option<String>,
    /// Tags of the video.
    #[serde(default, deserialize_with = "crate::serde_support::null_as_default")]
    pub tags: Vec<Option<String>>,
    /// Structured metadata sections (title plus links).
    #[serde(default, deserialize_with = "crate::serde_support::null_as_default")]
    pub meta_info: Vec<MetaInfo>,
    /// Whether the uploader is verified.
    pub uploader_verified: bool,
    /// Duration of the video in seconds; -1 when unknown.
    pub duration: i64,
    /// View count; -1 when unknown.
    pub views: i64,
    /// Like count; -1 when unknown.
    pub likes: i64,
    /// Dislike count; -1 when unknown.
    pub dislikes: i64,
    /// Subscriber count of the uploader; -1 when unknown.
    pub uploader_subscriber_count: i64,
    /// Upload timestamp in milliseconds since epoch; -1 when unknown.
    pub uploaded: i64,
    /// Audio-only stream variants.
    #[serde(default, deserialize_with = "crate::serde_support::null_as_default")]
    pub audio_streams: Vec<PipedStream>,
    /// Video stream variants.
    #[serde(default, deserialize_with = "crate::serde_support::null_as_default")]
    pub video_streams: Vec<PipedStream>,
    /// Related streams (videos).
    #[serde(default, deserialize_with = "crate::serde_support::null_as_default")]
    pub related_streams: Vec<StreamItem>,
    /// Available subtitles.
    #[serde(default, deserialize_with = "crate::serde_support::null_as_default")]
    pub subtitles: Vec<Subtitle>,
    /// Whether the video is a livestream.
    pub livestream: bool,
    /// Proxy URL prefix that stream URLs are relative to.
    pub proxy_url: Option<String>,
    /// Chapters of the video.
    #[serde(default, deserialize_with = "crate::serde_support::null_as_default")]
    pub chapters: Vec<ChapterSegment>,
    /// Preview frames for the player scrubber.
    #[serde(default, deserialize_with = "crate::serde_support::null_as_default")]
    pub preview_frames: Vec<PreviewFrames>,
    /// URL of the SABR streaming endpoint (from the player response).
    /// Signed and session-bound: never serialized into Piped JSON, never
    /// logged. Consumed internally by the SABR client.
    #[serde(skip)]
    pub server_abr_streaming_url: Option<String>,
    /// Base64url-encoded SABR player configuration (from the player
    /// response). Session-bound: never serialized into Piped JSON, never
    /// logged. Consumed internally by the SABR client.
    #[serde(skip)]
    pub video_playback_ustreamer_config: Option<String>,
    /// The content-bound PO token for this video (minted by the optional
    /// botguard sidecar, yt-sabr-4a). Never serialized into Piped JSON and
    /// never printed: [`PoToken`]'s `Debug` redacts it.
    #[serde(skip)]
    pub po_token: Option<PoToken>,
    /// The report URLs a signed-in player sends while playing
    /// (yt-watch-reports; `playbackTracking` of the player response).
    /// Signed: never serialized, never printed.
    #[serde(skip)]
    pub watch_reports: Option<WatchReportUrls>,
    /// Whether YouTube scheduled an ad for this playback (`adSlots` in
    /// the player response): a web-client SABR session then holds the
    /// video back for about the ad's length (sabr-wire.md "Wait
    /// tickets"). Not part of the Piped JSON.
    #[serde(skip)]
    pub ad_break: AdBreak,
    /// Whether the video is or was a live stream (a finished stream may
    /// have a chat replay). Not part of the Piped JSON; kept in the
    /// metadata cache ([`crate::in_cache_form`]).
    #[serde(
        default,
        skip_serializing_if = "crate::serde_support::outside_cache_form"
    )]
    pub was_live: bool,
    /// YouTube's loudness of the main audio track in dB above its target
    /// (the volume factor is `10^(-db/20)`); for the web player's volume
    /// normalisation. Not part of the Piped JSON; kept in the metadata
    /// cache ([`crate::in_cache_form`]).
    #[serde(
        default,
        skip_serializing_if = "crate::serde_support::outside_cache_form"
    )]
    pub loudness_db: Option<f32>,
}

/// A proof-of-origin token for SABR requests (yt-sabr-4a).
///
/// A secret: the only printed form is `<redacted>`, and it never
/// implements `Display`. Read the value with [`PoToken::expose`].
#[derive(Clone, PartialEq, Eq)]
pub struct PoToken(String);

impl PoToken {
    /// Wraps a freshly minted token value.
    #[must_use]
    pub fn new(secret: impl Into<String>) -> Self {
        Self(secret.into())
    }

    /// The token value, for putting on the wire only. Never print it.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for PoToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PoToken(<redacted>)")
    }
}

/// The two report URLs of a player response (yt-watch-reports). Their
/// query carries signed ids: the only printed form is `<redacted>`.
#[derive(Clone, PartialEq, Eq)]
pub struct WatchReportUrls {
    /// Sent once when playback starts (`/api/stats/playback`).
    pub playback: String,
    /// Sent while watching (`/api/stats/watchtime`).
    pub watchtime: String,
    /// The playback nonce the reports and the SABR session share.
    pub cpn: String,
}

impl std::fmt::Debug for WatchReportUrls {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("WatchReportUrls(<redacted>)")
    }
}

impl Streams {
    /// Whether any format has a plain (non-SABR) link to play. A SABR-only
    /// answer keeps its formats with an empty URL (rustypipe patch 10), so
    /// "no formats" is not the test (fix-sabr-only).
    #[must_use]
    pub fn has_plain_links(&self) -> bool {
        self.video_streams
            .iter()
            .chain(&self.audio_streams)
            .any(PipedStream::has_url)
    }
}

impl PipedStream {
    /// Whether the stream has a link to fetch (an empty URL marks a format
    /// only SABR can serve).
    #[must_use]
    pub fn has_url(&self) -> bool {
        self.url.as_deref().is_some_and(|url| !url.is_empty())
    }
}

/// One downloadable stream (audio or video) of a video.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PipedStream {
    /// URL of the stream, proxied by the server.
    pub url: Option<String>,
    /// Container format (e.g. "webm", "mp4").
    pub format: Option<String>,
    /// Quality label (e.g. "1080p", "128K").
    pub quality: Option<String>,
    /// MIME type of the stream.
    pub mime_type: Option<String>,
    /// Codec of the stream.
    pub codec: Option<String>,
    /// ID of the audio track (multi-audio videos).
    pub audio_track_id: Option<String>,
    /// Name of the audio track.
    pub audio_track_name: Option<String>,
    /// Type of the audio track.
    pub audio_track_type: Option<String>,
    /// Locale of the audio track.
    pub audio_track_locale: Option<String>,
    /// Whether the stream is video-only (no audio).
    pub video_only: bool,
    /// YouTube itag of the format.
    pub itag: i32,
    /// Bitrate in bits per second; -1 when unknown.
    pub bitrate: i32,
    /// Start offset of the init segment in bytes.
    pub init_start: i32,
    /// End offset of the init segment in bytes.
    pub init_end: i32,
    /// Start offset of the index segment in bytes.
    pub index_start: i32,
    /// End offset of the index segment in bytes.
    pub index_end: i32,
    /// Video width in pixels; 0 when unknown.
    pub width: i32,
    /// Video height in pixels; 0 when unknown.
    pub height: i32,
    /// Frames per second; 0 when unknown.
    pub fps: i32,
    /// Content length in bytes; -1 when unknown.
    pub content_length: i64,
    /// YouTube `lastModified` of the format (microseconds since epoch as a
    /// string). Not part of the Piped JSON; used for SABR/segment cache keys.
    #[serde(skip)]
    pub last_modified: Option<String>,
    /// YouTube `xtags` of the format (e.g. audio language annotations).
    /// Not part of the Piped JSON.
    #[serde(skip)]
    pub xtags: Option<String>,
}

/// One subtitle track of a video.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Subtitle {
    /// URL of the subtitle file.
    pub url: Option<String>,
    /// MIME type of the subtitle (e.g. "text/vtt").
    pub mime_type: Option<String>,
    /// Display name of the subtitle (usually the language).
    pub name: Option<String>,
    /// Language code of the subtitle.
    pub code: Option<String>,
    /// Whether the subtitle is auto-generated.
    pub auto_generated: bool,
}

/// One entry of `Streams.relatedStreams` (a related video).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamItem {
    /// URL of the video (e.g. "/watch?v=...").
    pub url: Option<String>,
    /// Content type discriminator (always "stream" here).
    #[serde(rename = "type")]
    pub r#type: Option<String>,
    /// Title of the video.
    pub title: Option<String>,
    /// Thumbnail URL of the video.
    pub thumbnail: Option<String>,
    /// Name of the uploader.
    pub uploader_name: Option<String>,
    /// URL of the uploader's channel page.
    pub uploader_url: Option<String>,
    /// Thumbnail URL of the uploader.
    pub uploader_avatar: Option<String>,
    /// Upload date in a human-readable form.
    pub uploaded_date: Option<String>,
    /// Short description of the video.
    pub short_description: Option<String>,
    /// Duration of the video in seconds; -1 when unknown.
    pub duration: i64,
    /// View count; -1 when unknown.
    pub views: i64,
    /// Upload timestamp in milliseconds since epoch; -1 when unknown.
    pub uploaded: i64,
    /// Whether the uploader is verified.
    pub uploader_verified: bool,
    /// Whether the video is a short.
    pub is_short: bool,
    /// Whether the video is live right now (the web UI's LIVE badge). Not
    /// part of the Piped JSON (Piped marks live items by `duration: -1`);
    /// kept in the metadata cache ([`crate::in_cache_form`]).
    #[serde(
        default,
        skip_serializing_if = "crate::serde_support::outside_cache_form"
    )]
    pub is_live: bool,
    /// Who may watch the video, as its channel listing shows (lib-2).
    /// Not part of the Piped JSON; kept in the metadata cache like
    /// `is_live`, and recorded in `item_flags` by the feed refresher.
    #[serde(
        default,
        skip_serializing_if = "crate::serde_support::outside_cache_form"
    )]
    pub access: ItemAccess,
}

/// Who may watch a listed video.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ItemAccess {
    /// No restriction shown.
    #[default]
    Open,
    /// The listing shows a members-only badge.
    MembersOnly,
}

/// One chapter of a video.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChapterSegment {
    /// Title of the chapter.
    pub title: Option<String>,
    /// Image URL of the chapter.
    pub image: Option<String>,
    /// Start offset of the chapter in seconds.
    pub start: i32,
}

/// One preview-frame set for the player scrubber.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewFrames {
    /// URLs of the preview frames.
    #[serde(default, deserialize_with = "crate::serde_support::null_as_default")]
    pub urls: Vec<Option<String>>,
    /// Width of a frame in pixels.
    pub frame_width: i32,
    /// Height of a frame in pixels.
    pub frame_height: i32,
    /// Total number of frames; -1 when unknown.
    pub total_count: i32,
    /// Video duration covered by one frame, in milliseconds.
    pub duration_per_frame: i32,
    /// Number of frames per page along the x axis.
    pub frames_per_page_x: i32,
    /// Number of frames per page along the y axis.
    pub frames_per_page_y: i32,
}

/// One structured metadata section of a video (title plus links).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetaInfo {
    /// Title of the section.
    pub title: Option<String>,
    /// Description of the section.
    pub description: Option<String>,
    /// URLs of the section's links.
    #[serde(default, deserialize_with = "crate::serde_support::null_as_default")]
    pub urls: Vec<Option<String>>,
    /// Display texts of the section's links.
    #[serde(default, deserialize_with = "crate::serde_support::null_as_default")]
    pub url_texts: Vec<Option<String>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// fix-sabr-only: an empty URL is no plain link.
    #[test]
    fn only_formats_with_a_link_are_plain_links() {
        let format = |url: Option<&str>| PipedStream {
            url: url.map(str::to_owned),
            ..PipedStream::default()
        };
        let none = Streams::default();
        assert!(!none.has_plain_links());
        let url_less = Streams {
            video_streams: vec![format(Some("")), format(None)],
            audio_streams: vec![format(Some(""))],
            ..Streams::default()
        };
        assert!(!url_less.has_plain_links());
        let plain = Streams {
            audio_streams: vec![format(Some("")), format(Some("https://x.invalid/a"))],
            ..Streams::default()
        };
        assert!(plain.has_plain_links());
    }

    /// The display-only fields stay out of the Piped JSON but survive the
    /// metadata cache form; the secret SABR values stay out of both.
    /// lib-2: the listing's members-only badge follows the same rule as
    /// `is_live`: cache form only.
    #[test]
    fn members_only_lives_only_in_the_cache_form() {
        let item = StreamItem {
            access: ItemAccess::MembersOnly,
            ..Default::default()
        };
        let piped = serde_json::to_string(&item).expect("serializes");
        assert!(!piped.contains("access"), "{piped}");
        let cached = crate::in_cache_form(|| serde_json::to_string(&item)).expect("serializes");
        assert!(cached.contains("\"access\":\"membersOnly\""), "{cached}");
        let back: StreamItem = serde_json::from_str(&cached).expect("parses");
        assert_eq!(back.access, ItemAccess::MembersOnly);
        let old: StreamItem = serde_json::from_str(&piped).expect("parses");
        assert_eq!(old.access, ItemAccess::Open, "absent means not badged");
    }

    #[test]
    fn internal_fields_live_only_in_the_cache_form() {
        let streams = Streams {
            was_live: true,
            loudness_db: Some(1.5),
            po_token: Some(PoToken::new("SECRET-PO-TOKEN")),
            server_abr_streaming_url: Some("https://signed.example/sabr".to_owned()),
            related_streams: vec![StreamItem {
                is_live: true,
                ..Default::default()
            }],
            ..Default::default()
        };

        let piped = serde_json::to_string(&streams).expect("serializes");
        for field in ["wasLive", "loudnessDb", "isLive"] {
            assert!(
                !piped.contains(field),
                "Piped JSON carries {field}: {piped}"
            );
        }

        let cached = crate::in_cache_form(|| serde_json::to_string(&streams)).expect("serializes");
        for field in ["\"wasLive\":true", "\"loudnessDb\":1.5", "\"isLive\":true"] {
            assert!(cached.contains(field), "cache form lacks {field}: {cached}");
        }
        assert!(!cached.contains("SECRET-PO-TOKEN") && !cached.contains("signed.example"));
        let back: Streams = serde_json::from_str(&cached).expect("parses");
        assert!(back.was_live && back.related_streams[0].is_live);
        assert_eq!(back.loudness_db, Some(1.5));

        // The switch is scoped: the next plain serialization skips again.
        let again = serde_json::to_string(&streams).expect("serializes");
        assert_eq!(again, piped);
        // Defaults are not written even in the cache form.
        let plain = crate::in_cache_form(|| serde_json::to_string(&Streams::default()))
            .expect("serializes");
        assert_eq!(
            plain,
            serde_json::to_string(&Streams::default()).expect("serializes")
        );
    }

    /// A PO token never leaves the process: it is not serialized into the
    /// `/streams` JSON (neither direction) and never printed.
    #[test]
    fn po_token_is_never_serialized_or_printed() {
        let streams = Streams {
            po_token: Some(PoToken::new("SECRET-PO-TOKEN")),
            ..Default::default()
        };

        let json = serde_json::to_string(&streams).expect("serializes");
        assert!(!json.contains("SECRET-PO-TOKEN"), "JSON leaks the token");
        let lower = json.to_ascii_lowercase();
        assert!(!lower.contains("potoken"), "JSON carries the field: {json}");
        assert!(
            !lower.contains("po_token"),
            "JSON carries the field: {json}"
        );

        // Deserialization cannot smuggle one in either (serde skip).
        let back: Streams = serde_json::from_str(
            r#"{"uploaderVerified": false, "livestream": false,
                "duration": -1, "views": -1, "likes": -1,
                "dislikes": -1, "uploaderSubscriberCount": -1, "uploaded": -1,
                "poToken": "SECRET-PO-TOKEN", "po_token": "SECRET-PO-TOKEN"}"#,
        )
        .expect("parses");
        assert!(back.po_token.is_none());

        // Debug shows presence only, never the value.
        let debug = format!("{:?}", streams.po_token);
        assert_eq!(debug, "Some(PoToken(<redacted>))");
        let streams_debug = format!("{streams:?}");
        assert!(
            !streams_debug.contains("SECRET-PO-TOKEN"),
            "Streams Debug leaks the token"
        );
    }
}
