//! Tests for the token envelopes: round-trip, nonce freshness, tamper and
//! wrong-key detection, and the domain separation of derived keys.

use super::*;

fn key(secret: &str) -> TokenKey {
    TokenKey::derive(secret, TOKEN_KEY_DOMAIN)
}

#[test]
fn round_trip_returns_the_plaintext() {
    let key = key("instance-secret");
    let blob = encrypt(&key, b"oauth-access-token").expect("encryption succeeds");
    let plain = decrypt(&key, &blob).expect("decryption succeeds");
    assert_eq!(plain, b"oauth-access-token", "the plaintext comes back");
    assert_eq!(blob[0], VERSION_AES_256_GCM, "the version byte is first");
    assert!(
        !blob
            .windows(b"oauth-access-token".len())
            .any(|w| w == b"oauth-access-token"),
        "the plaintext never appears in the envelope"
    );
}

#[test]
fn the_same_plaintext_encrypts_to_different_envelopes() {
    let key = key("instance-secret");
    let first = encrypt(&key, b"same").expect("encryption succeeds");
    let second = encrypt(&key, b"same").expect("encryption succeeds");
    assert_ne!(first, second, "a fresh nonce per call");
    assert_eq!(
        decrypt(&key, &first).expect("first opens"),
        decrypt(&key, &second).expect("second opens"),
        "both open to the same plaintext"
    );
}

#[test]
fn a_tampered_byte_fails_the_tag_check() {
    let key = key("instance-secret");
    let mut blob = encrypt(&key, b"token-value").expect("encryption succeeds");
    let middle = blob.len() / 2;
    blob[middle] ^= 0x01;
    let error = decrypt(&key, &blob).expect_err("the tampered envelope is refused");
    assert!(matches!(error, CryptoError::Decrypt), "{error}");
}

#[test]
fn a_wrong_key_fails_the_tag_check() {
    let blob = encrypt(&key("secret-a"), b"token-value").expect("encryption succeeds");
    let error = decrypt(&key("secret-b"), &blob).expect_err("the wrong key is refused");
    assert!(matches!(error, CryptoError::Decrypt), "{error}");
}

#[test]
fn malformed_envelopes_are_refused() {
    let key = key("instance-secret");
    for blob in [
        Vec::new(),
        vec![VERSION_AES_256_GCM],
        vec![0x02; 40],
        vec![VERSION_AES_256_GCM; NONCE_LEN + TAG_LEN],
    ] {
        let error = decrypt(&key, &blob).expect_err("the malformed envelope is refused");
        assert!(matches!(error, CryptoError::Decrypt), "{error}");
    }
}

#[test]
fn the_domains_produce_different_keys() {
    let direct = TokenKey::derive("shared-secret", TOKEN_KEY_DOMAIN);
    let fallback = TokenKey::derive("shared-secret", HASH_SECRET_DOMAIN);
    let blob = encrypt(&direct, b"token").expect("encryption succeeds");
    let error = decrypt(&fallback, &blob).expect_err("the other domain is a different key");
    assert!(matches!(error, CryptoError::Decrypt), "{error}");
}

#[test]
fn the_debug_repr_hides_the_key_bytes() {
    let key = key("instance-secret");
    let shown = format!("{key:?}");
    assert!(
        !shown.contains("instance"),
        "the secret stays out of logs: {shown}"
    );
}

#[test]
fn a_bound_envelope_opens_only_with_its_context() {
    let key = key("instance-secret");
    let blob = encrypt_bound(&key, b"cookie-jar", b"user-a").expect("encrypts");
    assert_eq!(
        decrypt_bound(&key, &blob, b"user-a").expect("same context opens"),
        b"cookie-jar"
    );
    assert!(
        decrypt_bound(&key, &blob, b"user-b").is_err(),
        "another context must fail the tag check"
    );
    assert!(
        decrypt(&key, &blob).is_err(),
        "an unbound open of a bound envelope must fail"
    );
}

#[test]
fn the_youtube_and_twitch_sub_keys_differ() {
    let twitch = TokenKey::derive("instance-secret", TOKEN_KEY_DOMAIN);
    let youtube = TokenKey::derive("instance-secret", YOUTUBE_COOKIE_KEY_DOMAIN);
    let blob = encrypt(&twitch, b"x").expect("encrypts");
    assert!(decrypt(&youtube, &blob).is_err(), "domain-separated keys");
}

#[test]
fn the_twitch_session_sub_key_differs_from_the_others() {
    let session = TokenKey::derive("instance-secret", TWITCH_SESSION_KEY_DOMAIN);
    let blob = encrypt(&session, b"x").expect("encrypts");
    for domain in [
        TOKEN_KEY_DOMAIN,
        YOUTUBE_COOKIE_KEY_DOMAIN,
        TWITCH_SESSION_HASH_SECRET_DOMAIN,
    ] {
        let other = TokenKey::derive("instance-secret", domain);
        assert!(decrypt(&other, &blob).is_err(), "{domain} is separate");
    }
}
