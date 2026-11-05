//! Settings for the outbound rate limit and circuit breaker.

use std::time::Duration;

/// Outbound politeness settings: the steady request rate allowed per second,
/// how many requests may burst ahead of it, the concurrency cap, and the
/// backoff schedule of the circuit breaker when YouTube throttles the server.
#[derive(Debug, Clone, Copy)]
pub struct RateLimitConfig {
    /// Steady-state outbound requests per second.
    pub requests_per_second: u32,
    /// Extra requests allowed in a burst on top of the steady rate.
    pub burst: u32,
    /// Maximum concurrent outbound requests.
    pub max_concurrent: usize,
    /// First breaker backoff after a throttle error.
    pub backoff_initial: Duration,
    /// Upper bound for the breaker backoff (doubling is capped here).
    pub backoff_max: Duration,
}

impl Default for RateLimitConfig {
    fn default() -> Self {
        Self {
            requests_per_second: 3,
            burst: 10,
            max_concurrent: 6,
            backoff_initial: Duration::from_secs(30),
            backoff_max: Duration::from_secs(15 * 60),
        }
    }
}
