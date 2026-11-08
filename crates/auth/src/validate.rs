/// Check a new username. Returns a short human message usable directly in an
/// API error body.
pub fn validate_username(name: &str) -> Result<(), &'static str> {
    let name = name.trim();
    if name.is_empty() {
        return Err("username must not be empty");
    }
    if name.chars().count() > 64 {
        return Err("username must be at most 64 characters");
    }
    if name.chars().any(char::is_control) {
        return Err("username must not contain control characters");
    }
    Ok(())
}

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
