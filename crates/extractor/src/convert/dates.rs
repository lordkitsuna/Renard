use time::OffsetDateTime;

/// Converts an [`OffsetDateTime`] into epoch milliseconds.
pub(super) fn date_to_millis(date: OffsetDateTime) -> i64 {
    (date.unix_timestamp_nanos() / 1_000_000) as i64
}
