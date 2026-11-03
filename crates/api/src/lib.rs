//! axum JSON handlers for the Piped-compatible public API.
//!
//! One handler module per endpoint family; request and response types
//! come from the `model` crate.

mod config;

pub use crate::config::{ApiState, ConfigResponse, router};
