//! Server-rendered frontend: maud pages + embedded static assets.
//!
//! 5b adds the layout shell, the sign-in and home pages, the embedded
//! stylesheet, and the source-agnostic item card.

mod assets;
mod card;
mod layout;
mod pages;

pub use assets::{css_hash, static_css};
pub use card::{CardItem, ItemKind, item_card, safe_href};
pub use layout::{SessionView, layout};
pub use pages::router;

#[cfg(test)]
#[path = "assets_tests.rs"]
mod assets_tests;

#[cfg(test)]
#[path = "card_tests.rs"]
mod card_tests;

#[cfg(test)]
#[path = "layout_tests.rs"]
mod layout_tests;
