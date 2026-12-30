//! Parsing the byte range of a `Range` header.

use std::str::FromStr;

use crate::proxy_error::ProxyError;

/// A byte range from a `Range: bytes=START-END` header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByteRange {
    /// First byte, inclusive.
    pub start: u64,
    /// Last byte, inclusive; `None` for an open-ended range.
    pub end: Option<u64>,
}

impl FromStr for ByteRange {
    type Err = ProxyError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let rest = value
            .strip_prefix("bytes=")
            .ok_or_else(|| ProxyError::BadRange(value.to_string()))?;
        let (start, end) = rest
            .split_once('-')
            .ok_or_else(|| ProxyError::BadRange(value.to_string()))?;
        let start: u64 = start
            .parse()
            .map_err(|_| ProxyError::BadRange(value.to_string()))?;
        let end = if end.is_empty() {
            None
        } else {
            Some(
                end.parse()
                    .map_err(|_| ProxyError::BadRange(value.to_string()))?,
            )
        };
        Ok(Self { start, end })
    }
}

impl ByteRange {
    /// The range as a `range` query value: `START-END`, or `START-(clen-1)`
    /// when the range is open-ended and `content_length` is known; `None`
    /// when an open-ended range has no known (non-zero) content length.
    pub fn to_query_value(self, content_length: Option<u64>) -> Option<String> {
        let end = match self.end {
            Some(end) => end,
            // `clen=0` comes from the client's query: without the check the
            // subtraction overflowed (a panic in debug builds).
            None => {
                return content_length
                    .and_then(|clen| clen.checked_sub(1))
                    .map(|last| format!("{}-{last}", self.start));
            }
        };
        Some(format!("{}-{end}", self.start))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    fn parse(value: &str) -> ByteRange {
        ByteRange::from_str(value).expect("range parses")
    }

    #[test]
    fn parses_closed_range() {
        let range = parse("bytes=0-99");
        assert_eq!(
            range,
            ByteRange {
                start: 0,
                end: Some(99)
            }
        );
        assert_eq!(range.to_query_value(None), Some("0-99".to_string()));
        assert_eq!(
            range.to_query_value(Some(1000)),
            Some("0-99".to_string()),
            "closed range ignores clen"
        );
    }

    #[test]
    fn open_ended_range_uses_content_length() {
        let range = parse("bytes=100-");
        assert_eq!(range.end, None);
        assert_eq!(
            range.to_query_value(Some(1000)),
            Some("100-999".to_string())
        );
        assert_eq!(range.to_query_value(None), None);
    }

    #[test]
    fn open_ended_range_with_zero_content_length_has_no_query_value() {
        let range = parse("bytes=0-");
        assert_eq!(
            range.to_query_value(Some(0)),
            None,
            "clen=0 has no last byte; the Range header is forwarded instead"
        );
    }

    #[test]
    fn rejects_non_numeric_range() {
        assert!(matches!(
            ByteRange::from_str("bytes=abc"),
            Err(ProxyError::BadRange(_))
        ));
    }

    #[test]
    fn rejects_wrong_unit() {
        assert!(matches!(
            ByteRange::from_str("items=0-1"),
            Err(ProxyError::BadRange(_))
        ));
    }
}
