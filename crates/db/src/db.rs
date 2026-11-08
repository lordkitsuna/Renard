use sqlx::postgres::PgPool;
use sqlx::postgres::PgPoolOptions;

use crate::DbError;

/// A connection pool over the migrated database.
#[derive(Clone)]
pub struct Db {
    pub(crate) pool: PgPool,
}

impl Db {
    /// Connect to the database at `url` with a pool of at most
    /// `max_connections` connections.
    pub async fn connect(url: &str, max_connections: u32) -> Result<Db, DbError> {
        let pool = PgPoolOptions::new()
            .max_connections(max_connections)
            .connect(url)
            .await?;
        Ok(Db::from_pool(pool))
    }

    /// Run the embedded migrations. Safe to call repeatedly.
    pub async fn migrate(&self) -> Result<(), DbError> {
        sqlx::migrate!("./migrations").run(&self.pool).await?;
        Ok(())
    }

    /// Wrap an existing pool (used by `TestDb`).
    pub fn from_pool(pool: PgPool) -> Db {
        Db { pool }
    }

    /// The underlying pool, for raw queries in tests and jobs.
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }
}
