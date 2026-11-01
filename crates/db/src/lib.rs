//! PostgreSQL access: sqlx pool, embedded migrations, queries.
//!
//! Runtime queries only: `sqlx::query_as::<_, T>()` + `FromRow`, never the
//! `query!` macros. Migrations are embedded with `sqlx::migrate!`.
