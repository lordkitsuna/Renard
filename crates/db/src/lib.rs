//! PostgreSQL access: sqlx pool, embedded migrations, queries.
//!
//! Runtime queries only: `sqlx::query_as::<_, T>()` + `FromRow`, never the
//! `query!` macros. Migrations are embedded with `sqlx::migrate!`.

mod db;
mod error;
mod groups;
mod history;
mod playlists;
mod sessions;
mod subscriptions;
mod testing;
mod users;

pub use db::Db;
pub use error::DbError;
pub use groups::SubscriptionGroup;
pub use history::{HistoryRow, clamp_position};
pub use playlists::{Playlist, PlaylistVideo, PlaylistVideoInput, PublicPlaylist};
pub use sessions::Session;
pub use subscriptions::Subscription;
pub use testing::TestDb;
pub use users::User;

#[cfg(test)]
#[path = "migrations_tests.rs"]
mod tests;
