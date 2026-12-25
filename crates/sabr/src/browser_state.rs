//! The desktop browser's player-state layout (sabr-web-3).
//!
//! A signed-in Chromium on youtube.com (capture of 2026-12-24, 88 SABR
//! requests over 20 videos) reports far more in the client ABR state
//! (request field 1) than the reference clients: every field below, in
//! field-number order, zeros written out (the player's encoder writes
//! every set field), and no playback rate. A WEB-client session sends
//! this layout so its requests look like the browser's. Field meanings
//! are named after what the capture shows; the ones it does not explain
//! are written with the values it always carried.

use crate::messages::BROWSER_MESSAGE_WIDTH;
use crate::proto;

/// Video codec numbers in the capability block (field 38.1.1): the
/// capture lists AV1, VP9 and H.264 in this order, a codec the video
/// lacks left out (a live stream had no AV1).
pub const VIDEO_CODEC_AV1: i32 = 8;
/// VP9 (see [`VIDEO_CODEC_AV1`]).
pub const VIDEO_CODEC_VP9: i32 = 4;
/// H.264 (see [`VIDEO_CODEC_AV1`]).
pub const VIDEO_CODEC_AVC: i32 = 2;
/// Audio codec numbers (field 38.2.1): AAC first, then Opus (a live
/// stream, AAC only, listed just 1).
pub const AUDIO_CODEC_AAC: i32 = 1;
/// Opus (see [`AUDIO_CODEC_AAC`]).
pub const AUDIO_CODEC_OPUS: i32 = 3;

/// The best format of one video codec, as the capability block lists it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoCapability {
    /// [`VIDEO_CODEC_AV1`], [`VIDEO_CODEC_VP9`] or [`VIDEO_CODEC_AVC`].
    pub codec: i32,
    /// That codec's largest format: height and width (px).
    pub height: i32,
    /// See `height`.
    pub width: i32,
    /// Its frame rate.
    pub fps: i32,
    /// Its bitrate (bits/s).
    pub bitrate: i64,
}

/// The per-video capability block (state field 38): what the video
/// offers per codec. The browser derives it from the player response's
/// formats; [`MediaCapabilities::from_formats`] does the same.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MediaCapabilities {
    /// One entry per video codec, in the browser's codec order.
    pub video: Vec<VideoCapability>,
    /// The audio codecs, in the browser's order.
    pub audio: Vec<i32>,
}

/// One format for [`MediaCapabilities::from_formats`].
#[derive(Debug, Clone, Copy)]
pub struct CapabilityFormat<'a> {
    /// The codec string (`"av01.0.08M.08"`, `"vp9"`, `"avc1.640028"`,
    /// `"opus"`, `"mp4a.40.2"`).
    pub codec: &'a str,
    /// Video size in px (0 for audio).
    pub width: i32,
    /// See `width`.
    pub height: i32,
    /// Frame rate (0 for audio).
    pub fps: i32,
    /// Bitrate in bits/s.
    pub bitrate: i64,
}

fn video_codec(codec: &str) -> Option<i32> {
    let codec = codec.to_ascii_lowercase();
    if codec.starts_with("av01") {
        Some(VIDEO_CODEC_AV1)
    } else if codec.starts_with("vp9") || codec.starts_with("vp09") {
        Some(VIDEO_CODEC_VP9)
    } else if codec.starts_with("avc1") {
        Some(VIDEO_CODEC_AVC)
    } else {
        None
    }
}

fn audio_codec(codec: &str) -> Option<i32> {
    let codec = codec.to_ascii_lowercase();
    if codec.starts_with("mp4a") {
        Some(AUDIO_CODEC_AAC)
    } else if codec.starts_with("opus") {
        Some(AUDIO_CODEC_OPUS)
    } else {
        None
    }
}

impl MediaCapabilities {
    /// The block for a video's adaptive formats: per video codec its
    /// tallest format (the first of equal height, the player response
    /// lists the plain one before HDR), and which audio codecs exist.
    pub fn from_formats(formats: &[CapabilityFormat<'_>]) -> Self {
        let mut video = Vec::new();
        for codec in [VIDEO_CODEC_AV1, VIDEO_CODEC_VP9, VIDEO_CODEC_AVC] {
            let mut best: Option<&CapabilityFormat<'_>> = None;
            for format in formats
                .iter()
                .filter(|f| video_codec(f.codec) == Some(codec))
            {
                if best.is_none_or(|b| format.height.min(format.width) > b.height.min(b.width)) {
                    best = Some(format);
                }
            }
            if let Some(best) = best {
                video.push(VideoCapability {
                    codec,
                    height: best.height,
                    width: best.width,
                    fps: best.fps,
                    bitrate: best.bitrate,
                });
            }
        }
        let audio = [AUDIO_CODEC_AAC, AUDIO_CODEC_OPUS]
            .into_iter()
            .filter(|codec| formats.iter().any(|f| audio_codec(f.codec) == Some(*codec)))
            .collect();
        Self { video, audio }
    }

    /// The video's quality class: the short side of its best format
    /// (state field 72.2 and 72.5; 1080 for a portrait 1080x1920).
    pub fn max_quality(&self) -> i32 {
        self.video
            .iter()
            .map(|v| v.height.min(v.width))
            .max()
            .unwrap_or(0)
    }

    fn to_writer(&self, writer: &mut proto::Writer) {
        for v in &self.video {
            let mut child = proto::Writer::new();
            child.put_int32(1, v.codec);
            child.put_int32(2, 1);
            child.put_int32(3, v.height);
            child.put_int32(4, v.width);
            child.put_int32(11, v.fps);
            child.put_int64(12, v.bitrate);
            child.put_int32(15, 0);
            writer.put_message(1, &child);
        }
        for codec in &self.audio {
            let mut child = proto::Writer::new();
            child.put_int32(1, *codec);
            child.put_int32(2, 2);
            child.put_int32(6, 0);
            writer.put_message(2, &child);
        }
        // Constant in every captured request.
        let mut child = proto::Writer::new();
        child.put_int32(1, 249);
        child.put_int32(1, 350);
        writer.put_message_padded(4, &child, BROWSER_MESSAGE_WIDTH);
        writer.put_int32(5, 3);
    }
}

/// Where a request stands in the session (state fields 59 and 80).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RequestStage {
    /// The session's first request (59 = 2160, 80 = 1).
    #[default]
    First,
    /// A later request while no format is initialized yet, e.g. after a
    /// wait ticket (59 = 8192, 80 = 4).
    AwaitingInits,
    /// Any other request (59 = 8192, no 80).
    Streaming,
}

/// A quality the viewer picked by hand (sabr-web-5, capture 12-24): the
/// browser then reports state 13 (ms since the pick), 14 = 2, 16 (the
/// picked resolution) and 21 (the same), and lets the server choose the
/// format at that resolution. The pick lasts across videos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ManualSelection {
    /// Milliseconds since the pick.
    pub since_ms: i64,
    /// The picked resolution class (1080 for 1080p).
    pub resolution: i32,
}

/// The browser-only part of the player state. With it,
/// [`crate::messages::ClientAbrState`] encodes the browser layout.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BrowserAbrState {
    /// Milliseconds since the last seek (field 29; the session's start
    /// counts as one).
    pub since_seek_ms: i64,
    /// Milliseconds since the player started (field 36).
    pub elapsed_ms: i64,
    /// Milliseconds since the viewer last acted (field 39).
    pub since_action_ms: i64,
    /// The inline (small) player instead of a large one: field 34 is 5
    /// and 72.3/72.4 name 480/720; a large player sends 0, 0, 0.
    pub small_player: bool,
    /// The capability block (field 38).
    pub capabilities: MediaCapabilities,
    /// See [`RequestStage`].
    pub stage: RequestStage,
    /// The viewer's quality pick, if any.
    pub manual: Option<ManualSelection>,
    /// How long the previous request waited for its response (field 57,
    /// ms; the browser sends it from its second request on).
    pub latency_ms: Option<i64>,
}

impl BrowserAbrState {
    /// Writes the whole player state in the browser's layout. The
    /// arguments are the values the common state already holds.
    pub(crate) fn write_state(
        &self,
        common: &crate::messages::ClientAbrState,
        writer: &mut proto::Writer,
    ) {
        if let Some(manual) = self.manual {
            writer.put_int64(13, manual.since_ms);
            writer.put_int32(14, 2);
            writer.put_int32(16, manual.resolution);
        }
        writer.put_int32(18, common.viewport_width);
        writer.put_int32(19, common.viewport_height);
        writer.put_int32(21, self.manual.map_or(0, |manual| manual.resolution));
        writer.put_int64(23, common.bandwidth_estimate);
        writer.put_int64(28, common.player_time_ms);
        writer.put_int64(29, self.since_seek_ms);
        writer.put_int32(34, if self.small_player { 5 } else { 0 });
        writer.put_int64(36, self.elapsed_ms);
        let mut capabilities = proto::Writer::new();
        self.capabilities.to_writer(&mut capabilities);
        writer.put_message_padded(38, &capabilities, BROWSER_MESSAGE_WIDTH);
        writer.put_int64(39, self.since_action_ms);
        writer.put_int32(40, common.enabled_track_types);
        writer.put_bool(46, true);
        if let Some(latency) = self.latency_ms {
            writer.put_int64(57, latency);
        }
        writer.put_int32(58, 0);
        let first = self.stage == RequestStage::First;
        writer.put_int32(59, if first { 2160 } else { 8192 });
        writer.put_int32(68, 0);
        if !common.audio_track_id.is_empty() {
            // Not in the capture (its videos had one original track);
            // kept so a dubbed video's session stays on the original.
            writer.put_string(69, &common.audio_track_id);
        }
        writer.put_int32(71, 1);
        let quality = self.capabilities.max_quality();
        let (small_height, small_width) = if self.small_player {
            (480, 720)
        } else {
            (0, 0)
        };
        let mut display = proto::Writer::new();
        display.put_int32(1, 0);
        display.put_int32(2, quality);
        display.put_int32(3, small_height);
        display.put_int32(4, small_width);
        display.put_int32(5, quality);
        display.put_int32(6, 0);
        writer.put_message(72, &display);
        writer.put_int32(76, 0);
        let mut seventy_nine = proto::Writer::new();
        for (a, b) in [(1, 0), (2, 0), (2, 1)] {
            let mut entry = proto::Writer::new();
            entry.put_int32(1, a);
            entry.put_int32(2, b);
            seventy_nine.put_message(1, &entry);
        }
        writer.put_message_padded(79, &seventy_nine, BROWSER_MESSAGE_WIDTH);
        match self.stage {
            RequestStage::First => writer.put_int32(80, 1),
            RequestStage::AwaitingInits => writer.put_int32(80, 4),
            RequestStage::Streaming => {}
        }
        writer.put_int32(85, 1);
    }
}
