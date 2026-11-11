use std::time::Duration;

use extractor::PERSISTENT_MAX_AGE_SECS;

use crate::cache_sweep::{SWEEP_MAX_AGE_SECS, SWEEP_PERIOD};

#[test]
fn sweep_period_is_six_hours() {
    assert_eq!(SWEEP_PERIOD, Duration::from_secs(6 * 60 * 60));
}

#[test]
fn sweep_uses_the_seven_day_fallback_age() {
    assert_eq!(PERSISTENT_MAX_AGE_SECS, 604800);
    assert_eq!(SWEEP_MAX_AGE_SECS, PERSISTENT_MAX_AGE_SECS);
}
