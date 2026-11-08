use thiserror::Error;

/// Errors from the auth layer.
#[derive(Debug, Error)]
pub enum AuthError {
    /// Password hashing or verification failed.
    #[error("password hashing failed")]
    Hash(String),
    /// Generating random bytes failed.
    #[error("random number generation failed")]
    Random(String),
}
