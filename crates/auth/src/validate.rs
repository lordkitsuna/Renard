/// Check a new username and return it without its surrounding whitespace
/// (the form to store). Only ASCII letters, digits and `_`, `-`, `.` are
/// allowed, so no two names can look alike through lookalike letters or
/// invisible characters (decisions-d). Login does not use this: accounts
/// created before the rule keep signing in with their names as stored.
/// Returns a short human message usable directly in an API error body.
pub fn validate_username(name: &str) -> Result<&str, &'static str> {
    let name = name.trim();
    if name.is_empty() {
        return Err("username must not be empty");
    }
    let allowed = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.');
    if !name.bytes().all(allowed) {
        return Err(USERNAME_CHARACTERS);
    }
    if name.len() > 64 {
        return Err("username must be at most 64 characters");
    }
    Ok(name)
}

/// The refusal of a username with a character outside the allowed set.
pub const USERNAME_CHARACTERS: &str =
    "username may only contain ASCII letters, digits, '_', '-' and '.'";

/// Check a new password. Returns a short human message usable directly in an
/// API error body.
pub fn validate_password(password: &str) -> Result<(), &'static str> {
    let len = password.chars().count();
    if len < 8 {
        return Err("password must be at least 8 characters");
    }
    if len > 256 {
        return Err("password must be at most 256 characters");
    }
    Ok(())
}
