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

    /// The client's `Range` header text resolved against the file length
    /// `content_length` (the `clen` the URL carries):
    /// - `bytes=START-END` and `bytes=START-` parse as usual; an end before
    ///   its start, or a start at or past a known length, is
    ///   [`ProxyError::RangeNotSatisfiable`] (416, RFC 9110 14.1.2);
    /// - a suffix `bytes=-N` (the last N bytes) becomes `START-(clen-1)`
    ///   when the length is known, `Ok(None)` when it is not (the header
    ///   then goes upstream as it is), and 416 for `N = 0` or an empty file.
    pub fn resolve(text: &str, content_length: Option<u64>) -> Result<Option<Self>, ProxyError> {
        let unsatisfiable = ProxyError::RangeNotSatisfiable(content_length);
        if let Some(suffix) = text.strip_prefix("bytes=-") {
            let wanted: u64 = suffix
                .parse()
                .map_err(|_| ProxyError::BadRange(text.to_string()))?;
            if wanted == 0 {
                return Err(unsatisfiable);
            }
            return match content_length {
                None => Ok(None),
                Some(0) => Err(unsatisfiable),
                Some(clen) => Ok(Some(Self {
                    start: clen.saturating_sub(wanted),
                    end: Some(clen - 1),
                })),
            };
        }
        let range = Self::from_str(text)?;
        if range.end.is_some_and(|end| end < range.start)
            || content_length.is_some_and(|clen| range.start >= clen)
        {
            return Err(unsatisfiable);
        }
        Ok(Some(range))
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
    fn suffix_ranges_take_the_last_bytes() {
        assert_eq!(
            ByteRange::resolve("bytes=-100", Some(1000)).expect("resolves"),
            Some(ByteRange {
                start: 900,
                end: Some(999)
            }),
            "the last 100 of 1000 bytes"
        );
        assert_eq!(
            ByteRange::resolve("bytes=-5000", Some(1000)).expect("resolves"),
            Some(ByteRange {
                start: 0,
                end: Some(999)
            }),
            "a suffix longer than the file is the whole file"
        );
        assert_eq!(
            ByteRange::resolve("bytes=-100", None).expect("resolves"),
            None,
            "without a length the header goes upstream as it is"
        );
        assert!(matches!(
            ByteRange::resolve("bytes=-0", Some(1000)),
            Err(ProxyError::RangeNotSatisfiable(Some(1000)))
        ));
    }

    #[test]
    fn unsatisfiable_ranges_are_416() {
        for text in ["bytes=1000-", "bytes=1500-1600", "bytes=10-5"] {
            assert!(
                matches!(
                    ByteRange::resolve(text, Some(1000)),
                    Err(ProxyError::RangeNotSatisfiable(Some(1000)))
                ),
                "{text} cannot be served from 1000 bytes"
            );
        }
        assert_eq!(
            ByteRange::resolve("bytes=0-99", Some(1000)).expect("resolves"),
            Some(parse("bytes=0-99")),
            "a range inside the file is kept"
        );
        assert_eq!(
            ByteRange::resolve("bytes=5000-", None).expect("resolves"),
            Some(parse("bytes=5000-")),
            "without a length only the shape is checked"
        );
    }

    #[test]
    fn rejects_wrong_unit() {
        assert!(matches!(
            ByteRange::from_str("items=0-1"),
            Err(ProxyError::BadRange(_))
        ));
    }
}
