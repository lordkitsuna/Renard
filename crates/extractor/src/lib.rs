//! YouTube extraction behind the `Extractor` trait.
//!
//! Phase 1 adds the async trait and a rustypipe-backed implementation,
//! including PO tokens via rustypipe-botguard.

mod attestor;
mod botguard;
mod browser;
mod cached_extractor;
mod cdp;
mod channel_convert;
mod client_versions;
mod comment_tokens;
mod comments_convert;
mod convert;
pub mod extract_error;
pub mod extractor;
mod keeper_profile;
pub mod music_search;
mod music_search_fetch;
mod playlist_convert;
mod rate_limited_extractor;
mod resolved_cookies;
pub mod rusty_pipe_extractor;
mod search_convert;
mod session_keeper;
mod shared_arc;

pub use attestor::{ATTEST_VIDEO_ID, AttestError, Attestor};
pub use botguard::{
    BOTGUARD_CALL_TIMEOUT, BOTGUARD_TOKEN_FALLBACK_VALIDITY, BOTGUARD_TOKEN_REFRESH_MARGIN,
    BotguardClient, BotguardConfig, BotguardVersion,
};
pub use cached_extractor::CacheConfig;
pub use cached_extractor::CachedExtractor;
pub use cached_extractor::PERSISTENT_MAX_AGE_SECS;
pub use cached_extractor::PersistedEntry;
pub use cached_extractor::PersistentCache;
pub use cached_extractor::{Playability, PlayabilityRecorder};
pub use channel_convert::encode_tab_data;
pub use extract_error::ExtractError;
pub use extract_error::UnavailableKind;
pub use extractor::Extractor;
pub use rate_limited_extractor::RateLimitConfig;
pub use rate_limited_extractor::RateLimitedExtractor;
pub use rusty_pipe_extractor::RustyPipeExtractor;
pub use rusty_pipe_extractor::SabrPlayerClient;
pub use rusty_pipe_extractor::signed_in_player_client;
pub use rusty_pipe_extractor::{sabr_browser_headers, sabr_client_identity};
pub use session_keeper::{KeptSession, SessionKeeper};
