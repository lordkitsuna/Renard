use argon2::Argon2;
use argon2::password_hash::PasswordHasher;
use argon2::password_hash::PasswordVerifier;
use argon2::password_hash::phc::PasswordHash;
use std::sync::OnceLock;

use crate::AuthError;

/// The fixed password hashed for dummy verifications.
const DUMMY_PASSWORD: &str = "rustpiped-dummy-verification-password";

fn dummy_hash() -> &'static String {
    static DUMMY_HASH: OnceLock<String> = OnceLock::new();
    DUMMY_HASH.get_or_init(|| {
        let hash = Argon2::default()
            .hash_password(DUMMY_PASSWORD.as_bytes())
            .expect("hashing the fixed dummy password cannot fail");
        hash.to_string()
    })
}

/// Hash a password with argon2id (default parameters) and return the PHC
/// string to store in users.password_hash.
pub fn hash_password(password: &str) -> Result<String, AuthError> {
    let hash = Argon2::default()
        .hash_password(password.as_bytes())
        .map_err(|e| AuthError::Hash(e.to_string()))?;
    Ok(hash.to_string())
}

/// Verify a password against a stored PHC string. A malformed stored hash
/// counts as "not verified" and never panics.
pub fn verify_password(password: &str, phc_hash: &str) -> bool {
    match PasswordHash::new(phc_hash) {
        Ok(parsed) => Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok(),
        Err(_) => false,
    }
}

/// Run one verification against a lazily built fixed hash so that logins for
/// unknown users take about as long as real ones. The result is discarded.
///
/// # Panics
/// Never in practice: the fixed hash is built by this module and always parses.
pub fn dummy_verify(password: &str) {
    let dummy = dummy_hash();
    let parsed = PasswordHash::new(dummy).expect("a hash we built cannot be malformed");
    let _ = Argon2::default().verify_password(password.as_bytes(), &parsed);
}
