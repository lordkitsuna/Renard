//! Unit tests for session-token helpers.

use crate::hash_token;
use crate::new_token;

fn is_hex_digit(c: char) -> bool {
    c.is_ascii_hexdigit()
}

#[test]
fn new_token_is_64_hex_chars() {
    let token = new_token().expect("generating a token succeeds").token;
    assert_eq!(
        token.len(),
        64,
        "hex-encoded 32 bytes are 64 chars: {token}"
    );
    assert!(token.chars().all(is_hex_digit), "token is hex: {token}");
}

#[test]
fn two_tokens_differ() {
    let first = new_token().expect("generating a token succeeds").token;
    let second = new_token().expect("generating a token succeeds").token;
    assert_ne!(first, second, "tokens are random and unique");
}

#[test]
fn hash_token_matches_new_token_hash() {
    let new = new_token().expect("generating a token succeeds");
    assert_eq!(
        new.hash,
        hash_token(&new.token),
        "stored hash is the sha256 of the token"
    );
}

#[test]
fn hash_token_is_32_bytes_and_deterministic() {
    let hash = hash_token("correct horse battery");
    assert_eq!(hash.len(), 32, "sha256 is 32 bytes");
    assert_eq!(
        hash,
        hash_token("correct horse battery"),
        "hashing is deterministic"
    );
}

#[test]
fn hash_token_differs_for_different_tokens() {
    let first = hash_token("correct horse battery");
    let second = hash_token("correct horse stationery");
    assert_ne!(first, second, "different tokens hash differently");
}
