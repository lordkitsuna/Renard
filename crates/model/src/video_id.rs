//! Validated YouTube video identifier.
//!
//! A `VideoId` is an 11-character YouTube ID (`[A-Za-z0-9_-]`). Validating
//! once at the edge keeps the rest of the codebase free of raw ID strings.

use std::fmt;
use std::str::FromStr;

use thiserror::Error;

/// A validated YouTube video ID.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct VideoId(String);

impl VideoId {
    /// Creates a `VideoId` from a string, rejecting anything that is not a
    /// valid YouTube video ID.
    pub fn try_new(id: &str) -> Result<Self, InvalidVideoId> {
        Self::validate(id)?;
        Ok(Self(id.to_owned()))
    }

    /// The ID as a plain string.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn validate(id: &str) -> Result<(), InvalidVideoId> {
        if id.len() == 11 && id.bytes().all(is_id_char) {
            Ok(())
        } else {
            Err(InvalidVideoId(id.to_owned()))
        }
    }
}

fn is_id_char(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'
}

/// Error returned by `VideoId::try_new` and `VideoId::from_str` for a string
/// that is not a valid YouTube video ID.
#[derive(Debug, Error)]
#[error("invalid YouTube video ID: {0}")]
pub struct InvalidVideoId(String);

impl FromStr for VideoId {
    type Err = InvalidVideoId;

    fn from_str(id: &str) -> Result<Self, Self::Err> {
        Self::try_new(id)
    }
}

impl fmt::Display for VideoId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_id_is_accepted() {
        let id = VideoId::try_new("dQw4w9WgXcQ").unwrap();
        assert_eq!(id.as_str(), "dQw4w9WgXcQ", "as_str must return the input");
        assert_eq!(
            id.to_string(),
            "dQw4w9WgXcQ",
            "Display must return the input"
        );
    }

    #[test]
    fn wrong_lengths_are_rejected() {
        let too_short = VideoId::try_new("dQw4w9WgXc");
        assert!(too_short.is_err(), "10 characters must be rejected");
        let too_long = VideoId::try_new("dQw4w9WgXcQ1");
        assert!(too_long.is_err(), "12 characters must be rejected");
    }

    #[test]
    fn bad_characters_are_rejected() {
        let bang = VideoId::try_new("dQw4w9WgXc!");
        assert!(bang.is_err(), "a '!' is not part of the ID alphabet");
        let space = VideoId::try_new("dQw4w9Wg Xc");
        assert!(space.is_err(), "a space is not part of the ID alphabet");
    }
}
