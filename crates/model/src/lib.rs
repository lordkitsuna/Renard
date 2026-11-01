//! API JSON types (serde) for the Piped-compatible public API.
//!
//! One module per endpoint family (streams, channels, search, playlists,
//! comments, auth). Shapes follow the OpenAPI contract in PLAN.md
//! ("Inventory: API"). Pure data: no I/O here.

pub mod streams;
