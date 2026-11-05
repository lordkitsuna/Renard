//! An outbound rate limit and circuit breaker decorator for [`Extractor`].
//!
//! Throttles outbound calls to a steady rate plus burst, caps concurrency,
//! and short-circuits to [`ExtractError::Throttled`] after a throttle
//! error until an exponentially growing backoff elapses.

mod rate_config;
mod rate_layer;
mod throttle;

#[cfg(test)]
mod tests;

pub use rate_config::RateLimitConfig;
pub use rate_layer::RateLimitedExtractor;
