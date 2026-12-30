//! The cookie-session login of the web UI under `/ui` (phase 5a).
//!
//! The token of `start_session` travels in the `rp_session` cookie, which
//! only the `/ui` routes accept; the JSON API keeps ignoring cookies.
//! Every POST under `/ui` checks the `Origin` (or `Referer` when there is
//! no Origin) header against the request host, and the mutating routes
//! additionally compare a per-session CSRF token.

mod rescope;
mod session;
mod tokens;

pub use rescope::rescope_session_cookie;
pub(crate) use session::ui_router;
pub use session::{ResolvedWebSession, WebSession, WebSessionRejection, security_headers};
pub use tokens::{
    cookie_token, parse_form, parse_form_values, request_origin_ok, sanitize_next, verify_csrf,
};

#[cfg(test)]
#[path = "web_session_tests.rs"]
mod tests;
