//! The audio-track tags inside a format's `xtags` (fix-dub-track).
//!
//! rustypipe reads a track's type (`acont`) and language (`lang`) from
//! `xtags` only in the plain `acont=original:lang=en-US` form. The web
//! clients Renard's SABR sessions come from (WEB, MWEB, signed in or not)
//! send it as base64url protobuf instead: repeated entries of
//! `{1: key, 2: value}`, e.g. `ChEKBWFjb250EghvcmlnaW5hbAoNCgRsYW5nEgVlbi1VUw`
//! (`acont=original`, `lang=en-US`). Without the type every dubbed track
//! looked original, and a SABR session could pick any dub (live 12-26:
//! the Tamil auto-dub of a video whose original is English).

use base64::Engine as _;
use rustypipe::model::AudioTrackType;

/// The track type and language an `xtags` value names.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct XtagsTrack {
    pub track_type: Option<AudioTrackType>,
    pub lang: Option<String>,
}

/// The audio-track tags of `xtags`, in either form; nothing for a value
/// that is neither.
pub(super) fn xtags_track(xtags: &str) -> XtagsTrack {
    let mut track = XtagsTrack::default();
    for (key, value) in xtags_pairs(xtags) {
        match key.as_str() {
            "acont" => track.track_type = track_type(&value),
            "lang" if !value.is_empty() => track.lang = Some(value),
            _ => {}
        }
    }
    track
}

/// The `acont` values rustypipe knows (its kebab-case names).
fn track_type(value: &str) -> Option<AudioTrackType> {
    match value {
        "original" => Some(AudioTrackType::Original),
        "dubbed" => Some(AudioTrackType::Dubbed),
        "dubbed-auto" => Some(AudioTrackType::DubbedAuto),
        "descriptive" => Some(AudioTrackType::Descriptive),
        _ => None,
    }
}

/// The key/value pairs of `xtags`: the protobuf form, else the plain one.
fn xtags_pairs(xtags: &str) -> Vec<(String, String)> {
    // Base64 has `=` only as trailing padding; any other `=` is a pair.
    let unpadded = xtags.trim_end_matches('=');
    if unpadded.contains('=') {
        return xtags
            .split(':')
            .filter_map(|pair| pair.split_once('='))
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
            .collect();
    }
    let Ok(bytes) = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(unpadded) else {
        return Vec::new();
    };
    let mut pairs = Vec::new();
    let mut reader = Reader(&bytes);
    while let Some((field, value)) = reader.field() {
        if let (1, Field::Bytes(entry)) = (field, value) {
            let mut key = None;
            let mut text = None;
            let mut inner = Reader(entry);
            while let Some((field, value)) = inner.field() {
                if let Field::Bytes(raw) = value {
                    let raw = String::from_utf8_lossy(raw).into_owned();
                    match field {
                        1 => key = Some(raw),
                        2 => text = Some(raw),
                        _ => {}
                    }
                }
            }
            if let (Some(key), Some(text)) = (key, text) {
                pairs.push((key, text));
            }
        }
    }
    pairs
}

/// One protobuf field's payload; only length-delimited ones are kept.
enum Field<'a> {
    Bytes(&'a [u8]),
    Other,
}

/// A minimal protobuf reader over a byte slice.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn varint(&mut self) -> Option<u64> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let (&byte, rest) = self.0.split_first()?;
            self.0 = rest;
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }

    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        if self.0.len() < len {
            return None;
        }
        let (head, rest) = self.0.split_at(len);
        self.0 = rest;
        Some(head)
    }

    /// The next field number and payload; `None` at the end or on
    /// malformed input.
    fn field(&mut self) -> Option<(u64, Field<'a>)> {
        if self.0.is_empty() {
            return None;
        }
        let tag = self.varint()?;
        let payload = match tag & 7 {
            0 => {
                self.varint()?;
                Field::Other
            }
            1 => {
                self.take(8)?;
                Field::Other
            }
            2 => {
                let len = usize::try_from(self.varint()?).ok()?;
                Field::Bytes(self.take(len)?)
            }
            5 => {
                self.take(4)?;
                Field::Other
            }
            _ => return None,
        };
        Some((tag >> 3, payload))
    }
}

#[cfg(test)]
#[path = "xtags_tests.rs"]
mod xtags_tests;
