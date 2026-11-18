//! Test helper: a throwaway Postgres schema per test.
//!
//! The connection URL is read from the file named by the `RUSTPIPED_TEST_DB_FILE`
//! environment variable, else `.agent-db-url` found by walking up from this
//! crate's directory. The URL is never printed (neither in panics nor logs).

use sqlx::postgres::PgPool;
use sqlx::postgres::PgPoolOptions;
use uuid::Uuid;

use crate::Db;

/// A database bound to a fresh, throwaway schema.
///
/// Each test creates one with [`TestDb::new`], runs against `db`, then calls
/// [`TestDb::drop_schema`] to clean up.
pub struct TestDb {
    db: Db,
    schema: String,
    admin: PgPool,
}

impl TestDb {
    /// The database bound to this schema.
    pub fn db(&self) -> &Db {
        &self.db
    }

    /// Create a fresh schema, migrate it, and return the bound database.
    ///
    /// # Panics
    ///
    /// Panics when the database URL file is missing, the database is
    /// unreachable, or the migrations fail to apply.
    pub async fn new() -> TestDb {
        let url = read_url();
        // The schema is generated hex only, so it is safe to interpolate.
        let schema = format!("t_{}", &Uuid::new_v4().simple().to_string()[..16]);
        let admin = PgPoolOptions::new()
            .max_connections(1)
            .connect(&url)
            .await
            .expect("test database is reachable");
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE SCHEMA {schema}")))
            .execute(&admin)
            .await
            .expect("creating the throwaway schema succeeded");
        let hook_schema = schema.clone();
        let pool = PgPoolOptions::new()
            .max_connections(2)
            .after_connect(move |conn, _meta| {
                let schema = hook_schema.clone();
                Box::pin(async move {
                    sqlx::query(sqlx::AssertSqlSafe(format!("SET search_path TO {schema}")))
                        .execute(&mut *conn)
                        .await?;
                    Ok(())
                })
            })
            .connect(&url)
            .await
            .expect("test database is reachable");
        let db = Db::from_pool(pool);
        db.migrate().await.expect("migrations apply");
        TestDb { db, schema, admin }
    }

    /// Drop the throwaway schema and close the pools.
    ///
    /// # Panics
    /// Panics when the test database cannot be reached or the schema
    /// cannot be dropped (test-only helper).
    pub async fn drop_schema(self) {
        // The schema is generated hex only, so it is safe to interpolate.
        let result = sqlx::query(sqlx::AssertSqlSafe(format!(
            "DROP SCHEMA {} CASCADE",
            self.schema
        )))
        .execute(&self.admin)
        .await;
        assert!(result.is_ok(), "dropping the throwaway schema failed");
    }
}

fn read_url() -> String {
    let path = std::env::var_os("RUSTPIPED_TEST_DB_FILE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(find_db_url_file);
    let url = std::fs::read_to_string(&path).unwrap_or_else(|_| {
        panic!(
            "test database URL file is missing at {}; \
             create it (it is gitignored) or set RUSTPIPED_TEST_DB_FILE",
            path.display()
        )
    });
    url.trim().to_string()
}

fn find_db_url_file() -> std::path::PathBuf {
    let mut directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    loop {
        let candidate = directory.join(".agent-db-url");
        if candidate.is_file() {
            return candidate;
        }
        match directory.parent() {
            Some(parent) => directory = parent,
            None => break,
        }
    }
    panic!(
        "test database URL file .agent-db-url not found above {}",
        env!("CARGO_MANIFEST_DIR")
    );
}
