//! Password hashing (argon2id) and session-token helpers.
//!
//! Pure functions only: no routes, config or database access.

mod error;
mod password;
mod token;
mod validate;

pub use error::AuthError;
pub use password::dummy_verify;
pub use password::hash_password;
pub use password::verify_password;
pub use token::NewToken;
pub use token::hash_token;
pub use token::new_token;
pub use validate::USERNAME_CHARACTERS;
pub use validate::validate_password;
pub use validate::validate_username;

#[cfg(test)]
#[path = "password_tests.rs"]
mod password_tests;

#[cfg(test)]
#[path = "token_tests.rs"]
mod token_tests;

#[cfg(test)]
#[path = "validate_tests.rs"]
mod validate_tests;
