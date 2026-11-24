//! Unit tests for the API key minting: format, uniqueness, and the
//! stored pieces.

use super::*;

#[test]
fn new_api_key_shape() {
    let minted = new_api_key().expect("generation succeeds");
    assert!(
        minted.key.starts_with("rpk_"),
        "the key carries the fixed prefix: {}",
        minted.key
    );
    assert_eq!(
        minted.key.len(),
        4 + 64,
        "the key is rpk_ plus 32 hex bytes"
    );
    assert!(
        minted.key[4..].chars().all(|c| c.is_ascii_hexdigit()),
        "the body is hex: {}",
        minted.key
    );
    assert_eq!(
        minted.prefix,
        &minted.key[..8],
        "the display prefix is the first eight characters"
    );
    assert_eq!(
        minted.hash,
        auth::hash_token(&minted.key),
        "the stored hash is sha256 of the full key"
    );
}

#[test]
fn new_api_keys_are_distinct() {
    let first = new_api_key().expect("generation succeeds");
    let second = new_api_key().expect("generation succeeds");
    assert_ne!(first.key, second.key, "two keys differ");
    assert_ne!(first.hash, second.hash, "two hashes differ");
}
