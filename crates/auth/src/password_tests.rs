//! Unit tests for password hashing and verification.

use crate::dummy_verify;
use crate::hash_password;
use crate::verify_password;

#[test]
fn hash_then_verify_succeeds() {
    let password = "correct horse battery";
    let hash = hash_password(password).expect("hashing a valid password succeeds");
    assert!(
        verify_password(password, &hash),
        "a fresh hash verifies its password"
    );
}

#[test]
fn verify_rejects_wrong_password() {
    let hash = hash_password("correct horse battery").expect("hashing a valid password succeeds");
    assert!(
        !verify_password("wrong horse battery", &hash),
        "a different password is rejected"
    );
}

#[test]
fn two_hashes_of_same_password_differ() {
    let password = "correct horse battery";
    let first = hash_password(password).expect("hashing a valid password succeeds");
    let second = hash_password(password).expect("hashing a valid password succeeds");
    assert_ne!(first, second, "each hash uses a fresh random salt");
}

#[test]
fn hash_is_phc_argon2id() {
    let hash = hash_password("correct horse battery").expect("hashing a valid password succeeds");
    assert!(
        hash.starts_with("$argon2id$"),
        "PHC string is argon2id, got: {hash}"
    );
}

#[test]
fn verify_rejects_garbage_hash() {
    let password = "correct horse battery";
    let real = hash_password(password).expect("hashing a valid password succeeds");
    let truncated = &real[..real.len() - 1];
    for garbage in ["", "not a hash", truncated] {
        assert!(
            !verify_password(password, garbage),
            "garbage hash {garbage:?} is treated as not verified"
        );
    }
}

#[test]
fn verify_unicode_password() {
    let password = "pässwörd-密码-🚀";
    let hash = hash_password(password).expect("hashing a valid password succeeds");
    assert!(
        verify_password(password, &hash),
        "unicode passwords round-trip"
    );
}

#[test]
fn dummy_verify_does_not_panic() {
    dummy_verify("correct horse battery");
    dummy_verify("");
}
