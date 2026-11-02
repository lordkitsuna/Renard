//! The `expire` query check for videoplayback requests.

/// Whether the `expire` value (unix seconds) is in the past.
///
/// A missing value never expires; an unparseable value is treated as expired,
/// matching the parse failure in piped-proxy (main.rs:384-396).
pub(crate) fn is_expired(expire: Option<&str>, now_secs: u64) -> bool {
    let Some(expire) = expire else {
        return false;
    };
    let Ok(expiry) = expire.parse::<i64>() else {
        return true;
    };
    now_secs as i64 > expiry
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn past_value_is_expired() {
        assert!(is_expired(Some("1000"), 1001), "a past expiry is expired");
    }

    #[test]
    fn future_value_is_not_expired() {
        assert!(
            !is_expired(Some("1000"), 999),
            "a future expiry is not expired"
        );
        assert!(
            !is_expired(Some("1000"), 1000),
            "an equal expiry is not expired"
        );
    }

    #[test]
    fn missing_value_is_not_expired() {
        assert!(!is_expired(None, 0), "no value means no check");
    }

    #[test]
    fn unparseable_value_is_expired() {
        assert!(
            is_expired(Some("not-a-number"), 0),
            "a garbage expiry is rejected"
        );
    }
}
