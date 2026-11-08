use getrandom::fill;
use hex::encode;
use sha2::Digest;
use sha2::Sha256;

use crate::AuthError;

/// A freshly generated session token and the hash to store for it.
pub struct NewToken {
    /// The bearer token for the client: 32 random bytes, hex-encoded (64 chars).
    pub token: String,
    /// sha256 of the token bytes, to store in sessions.token_hash.
    pub hash: Vec<u8>,
}

/// Generate a session token from 32 OS-random bytes.
pub fn new_token() -> Result<NewToken, AuthError> {
    let mut bytes: [u8; 32] = [0; 32];
    fill(&mut bytes).map_err(|e| AuthError::Random(e.to_string()))?;
    let token = encode(bytes);
    let hash = hash_token(&token);
    Ok(NewToken { token, hash })
}

/// sha256 of the token's UTF-8 bytes (32 bytes).
pub fn hash_token(token: &str) -> Vec<u8> {
    let digest = Sha256::digest(token.as_bytes());
    digest.to_vec()
}
