//! YouTube extraction behind the `Extractor` trait.
//!
//! Phase 1 adds the async trait and a rustypipe-backed implementation,
//! including PO tokens via rustypipe-botguard.

mod channel_convert;
mod convert;
pub mod extract_error;
pub mod extractor;
pub mod rusty_pipe_extractor;
mod search_convert;

pub use extract_error::ExtractError;
pub use extractor::Extractor;
pub use rusty_pipe_extractor::RustyPipeExtractor;
