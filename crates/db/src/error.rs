use thiserror::Error;

/// Errors from the database layer.
#[derive(Debug, Error)]
pub enum DbError {
    /// A user with this username (case-insensitive) already exists.
    #[error("username is already taken")]
    UsernameTaken,
    /// An input value is outside the range the database stores.
    #[error("input value is invalid: {0}")]
    InvalidInput(&'static str),
    /// A stored encrypted secret could not be sealed or opened (wrong key
    /// or corrupt row). The message is fixed text: it never carries
    /// key or secret material.
    #[error("stored secret could not be decrypted; relink required")]
    SecretSeal,
    /// A query or pool operation failed.
    #[error(transparent)]
    Sqlx(#[from] sqlx::Error),
    /// The embedded migrations failed to apply.
    #[error(transparent)]
    Migrate(#[from] sqlx::migrate::MigrateError),
}
