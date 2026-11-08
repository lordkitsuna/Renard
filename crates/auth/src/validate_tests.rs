//! Unit tests for username and password validation.

use crate::validate_password;
use crate::validate_username;

#[test]
fn username_accepts_valid_names() {
    for name in ["alice", "a", "üñíçødé", "user-123"] {
        assert!(
            validate_username(name).is_ok(),
            "valid username {name:?} accepted"
        );
    }
    let exactly_64 = "a".repeat(64);
    assert!(
        validate_username(&exactly_64).is_ok(),
        "a 64-char username is at the limit and accepted"
    );
}

#[test]
fn username_rejects_invalid_names() {
    for name in ["", "   ", "\t\n", "abc\x00def"] {
        assert!(
            validate_username(name).is_err(),
            "invalid username {name:?} rejected"
        );
    }
    let too_long = "a".repeat(65);
    assert!(
        validate_username(&too_long).is_err(),
        "a 65-char username is rejected"
    );
}

#[test]
fn password_accepts_valid_passwords() {
    for password in ["correct horse battery", "12345678", "pässwörd-密码-🚀"] {
        assert!(
            validate_password(password).is_ok(),
            "valid password of length {} accepted",
            password.chars().count()
        );
    }
    let exactly_256 = "a".repeat(256);
    assert!(
        validate_password(&exactly_256).is_ok(),
        "a 256-char password is at the limit and accepted"
    );
}

#[test]
fn password_rejects_invalid_passwords() {
    for password in ["", "1234567"] {
        assert!(
            validate_password(password).is_err(),
            "short password of length {} rejected",
            password.chars().count()
        );
    }
    let too_long = "a".repeat(257);
    assert!(
        validate_password(&too_long).is_err(),
        "a 257-char password is rejected"
    );
}
