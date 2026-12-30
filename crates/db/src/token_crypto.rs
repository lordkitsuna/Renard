//! Encryption of secrets at rest (Twitch OAuth tokens, YouTube login
//! cookies): AES-256-GCM
//! envelopes keyed by a per-instance sub-key derived from a configured
//! secret with a domain-separation label, so the encryption key can never
//! collide with any other use of the same secret.
//!
//! The envelope layout is `[version][12-byte nonce][ciphertext][16-byte
//! GCM tag]`. Version `0x01` is AES-256-GCM. A wrong key, a tampered byte
//! or a malformed envelope all fail the tag check and return
//! [`CryptoError::Decrypt`]; the plaintext is never returned on those
//! paths.

use openssl::symm::Cipher;
use sha2::Digest;
use sha2::Sha256;

/// The envelope version byte of AES-256-GCM.
const VERSION_AES_256_GCM: u8 = 0x01;

/// The AES-GCM nonce length.
const NONCE_LEN: usize = 12;

/// The AES-GCM tag length.
const TAG_LEN: usize = 16;

// The domain labels below keep the project's old name on purpose (the
// Renard rename, rebrand-1): they derive the keys of secrets already
// stored, and a new label would make every stored token and cookie
// undecryptable.

/// The domain label for the Twitch token sub-key derived from `token_key`.
pub const TOKEN_KEY_DOMAIN: &str = "rustpiped:twitch-tokens:v1";

/// The domain label for the Twitch token sub-key derived from the legacy
/// `hash_secret` (a weaker fallback; `token_key` is preferred).
pub const HASH_SECRET_DOMAIN: &str = "rustpiped:twitch-tokens-from-hash-secret:v1";

/// The domain label for the YouTube login-cookie sub-key (yt-auth-2),
/// derived from the same instance secret as the Twitch key but never equal
/// to it.
pub const YOUTUBE_COOKIE_KEY_DOMAIN: &str = "rustpiped:youtube-cookies:v1";

/// The domain label for the YouTube cookie sub-key derived from the legacy
/// `hash_secret` (when no `token_key` is set).
pub const YOUTUBE_COOKIE_HASH_SECRET_DOMAIN: &str = "rustpiped:youtube-cookies-from-hash-secret:v1";

/// The domain label for the Twitch session-token sub-key (ad-free viewing),
/// derived from `[twitch] token_key`.
pub const TWITCH_SESSION_KEY_DOMAIN: &str = "rustpiped:twitch-session:v1";

/// The domain label for the Twitch session-token sub-key derived from the
/// legacy `hash_secret` (when no `token_key` is set).
pub const TWITCH_SESSION_HASH_SECRET_DOMAIN: &str = "rustpiped:twitch-session-from-hash-secret:v1";

/// A failure of envelope encryption or decryption.
#[derive(Debug, thiserror::Error)]
pub enum CryptoError {
    /// The random source failed (encryption only).
    #[error("random bytes unavailable")]
    Random,
    /// The cipher call failed (encryption only).
    #[error("encryption failed")]
    Encrypt,
    /// The envelope is malformed or its tag does not verify: wrong key or
    /// tampered storage.
    #[error("the stored secret is corrupt or was written with another key")]
    Decrypt,
}

/// A derived 32-byte encryption key. Its bytes are never displayed.
pub struct TokenKey {
    bytes: [u8; 32],
}

impl std::fmt::Debug for TokenKey {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("TokenKey").finish_non_exhaustive()
    }
}

impl TokenKey {
    /// Derives a sub-key (Twitch tokens, YouTube cookies, Twitch session)
    /// from the instance secret with a fixed domain label
    /// (`SHA-256(label || "\n" || secret)`). The label keeps this key
    /// distinct from every other use of the same secret.
    #[must_use]
    pub fn derive(secret: &str, domain: &str) -> TokenKey {
        let mut hasher = Sha256::new();
        hasher.update(domain.as_bytes());
        hasher.update(b"\n");
        hasher.update(secret.as_bytes());
        TokenKey {
            bytes: hasher.finalize().into(),
        }
    }
}

/// Encrypts `plaintext` into a fresh envelope (random nonce per call, so
/// the same secret never produces the same bytes twice).
///
/// # Errors
/// [`CryptoError::Random`] or [`CryptoError::Encrypt`] when the cipher or
/// the system random source fails.
pub fn encrypt(key: &TokenKey, plaintext: &[u8]) -> Result<Vec<u8>, CryptoError> {
    encrypt_bound(key, plaintext, &[])
}

/// Like [`encrypt`], with `context` as GCM associated data: the envelope
/// opens only with the same `context` (e.g. the owning user id), so it
/// cannot be moved to another row. Same envelope layout; the context is
/// not stored.
///
/// # Errors
/// As [`encrypt`].
pub fn encrypt_bound(
    key: &TokenKey,
    plaintext: &[u8],
    context: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    let mut nonce = [0_u8; NONCE_LEN];
    openssl::rand::rand_bytes(&mut nonce).map_err(|_| CryptoError::Random)?;
    let mut tag = [0_u8; TAG_LEN];
    let ciphertext = openssl::symm::encrypt_aead(
        Cipher::aes_256_gcm(),
        &key.bytes,
        Some(&nonce),
        context,
        plaintext,
        &mut tag,
    )
    .map_err(|_| CryptoError::Encrypt)?;
    let mut blob = Vec::with_capacity(1 + NONCE_LEN + ciphertext.len() + TAG_LEN);
    blob.push(VERSION_AES_256_GCM);
    blob.extend_from_slice(&nonce);
    blob.extend_from_slice(&ciphertext);
    blob.extend_from_slice(&tag);
    Ok(blob)
}

/// Decrypts an envelope written by [`encrypt`].
///
/// # Errors
/// [`CryptoError::Decrypt`] when the version is unknown, the envelope is
/// truncated, the key is different, or any byte was tampered with.
pub fn decrypt(key: &TokenKey, blob: &[u8]) -> Result<Vec<u8>, CryptoError> {
    decrypt_bound(key, blob, &[])
}

/// Decrypts an envelope written by [`encrypt_bound`] with the same
/// `context`.
///
/// # Errors
/// As [`decrypt`], and also when `context` differs.
pub fn decrypt_bound(key: &TokenKey, blob: &[u8], context: &[u8]) -> Result<Vec<u8>, CryptoError> {
    let (&version, rest) = blob.split_first().ok_or(CryptoError::Decrypt)?;
    if version != VERSION_AES_256_GCM || rest.len() <= NONCE_LEN + TAG_LEN {
        return Err(CryptoError::Decrypt);
    }
    let (nonce, rest) = rest.split_at(NONCE_LEN);
    let split = rest.len() - TAG_LEN;
    let (ciphertext, tag) = rest.split_at(split);
    let plaintext = openssl::symm::decrypt_aead(
        Cipher::aes_256_gcm(),
        &key.bytes,
        Some(nonce),
        context,
        ciphertext,
        tag,
    )
    .map_err(|_| CryptoError::Decrypt)?;
    Ok(plaintext)
}

#[cfg(test)]
#[path = "token_crypto_tests.rs"]
mod tests;
