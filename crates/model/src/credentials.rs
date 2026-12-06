//! A user's YouTube account credentials, passed per request (yt-auth-1).

use std::fmt;

/// One user's YouTube login cookie jar (a `Cookie` header value,
/// `NAME=value; NAME2=value2`), passed down per request so that a fetch is
/// made as that user.
///
/// Deliberately opaque: no `Display`, no serde, and `Debug` prints only the
/// length. The value leaves this type only through
/// [`Credentials::expose_cookie`], whose name marks every place that
/// handles the secret.
#[derive(Clone, PartialEq, Eq)]
pub struct Credentials {
    cookie: String,
}

impl Credentials {
    /// Wraps a `Cookie` header value; `None` when it is blank.
    #[must_use]
    pub fn from_cookie_header(cookie: impl Into<String>) -> Option<Self> {
        let cookie = cookie.into();
        if cookie.trim().is_empty() {
            return None;
        }
        Some(Self { cookie })
    }

    /// The raw cookie jar. Never log or echo it.
    #[must_use]
    pub fn expose_cookie(&self) -> &str {
        &self.cookie
    }
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credentials")
            .field("cookie_len", &self.cookie.len())
            .finish()
    }
}

#[cfg(test)]
#[path = "credentials_tests.rs"]
mod credentials_tests;
