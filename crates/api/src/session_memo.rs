//! One session lookup per request (decisions-d).
//!
//! A request used to look its session up several times: the login gate,
//! then the handler's own check (a bearer token, the web session cookie),
//! then the cookie re-scoping after the page. Each lookup is a database
//! round trip that also writes the session's `last_used_at`.
//!
//! [`with_session_memo`] runs a request with an empty memo, and
//! [`session_user`] answers a token hash already looked up during that
//! request from it. Only answers are kept, never failures. The memo is a
//! task-local (like the web UI's image-proxy settings), so the many
//! handlers that check a token from their `HeaderMap` share it without a
//! new parameter. Outside a request (tests, background tasks) every call
//! asks the database.

use std::cell::RefCell;

use axum::extract::Request;
use axum::middleware::Next;
use axum::response::Response;

/// What a lookup found: the user and the session, or nothing.
type Found = Option<(db::User, db::Session)>;

/// One remembered lookup.
struct Lookup {
    token_hash: Vec<u8>,
    found: Found,
}

tokio::task_local! {
    /// The lookups of the request being served.
    static LOOKUPS: RefCell<Vec<Lookup>>;
}

/// Runs the rest of the request with an empty session memo.
pub async fn with_session_memo(request: Request, next: Next) -> Response {
    LOOKUPS
        .scope(RefCell::new(Vec::new()), next.run(request))
        .await
}

/// The user and session behind `token_hash`, as
/// [`db::Db::session_user`] answers (which refreshes `last_used_at`), but
/// at most one database lookup per hash and request.
///
/// # Errors
/// The database's, which is not remembered.
pub async fn session_user(db: &db::Db, token_hash: &[u8]) -> Result<Found, db::DbError> {
    if let Some(found) = remembered(token_hash) {
        return Ok(found);
    }
    let found = db.session_user(token_hash).await?;
    // Outside a request there is no memo to fill.
    let _outside = LOOKUPS.try_with(|lookups| {
        lookups.borrow_mut().push(Lookup {
            token_hash: token_hash.to_vec(),
            found: found.clone(),
        });
    });
    Ok(found)
}

/// Forgets the request's lookups: after it deleted a session or a user,
/// a later lookup must ask the database again.
pub fn forget() {
    let _outside = LOOKUPS.try_with(|lookups| lookups.borrow_mut().clear());
}

/// The remembered answer for `token_hash`, if this request has one.
fn remembered(token_hash: &[u8]) -> Option<Found> {
    LOOKUPS
        .try_with(|lookups| {
            lookups
                .borrow()
                .iter()
                .find(|lookup| lookup.token_hash == token_hash)
                .map(|lookup| lookup.found.clone())
        })
        .ok()
        .flatten()
}

#[cfg(test)]
#[path = "session_memo_tests.rs"]
mod session_memo_tests;
