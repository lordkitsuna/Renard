//! Keeps users' stored YouTube cookies current (sabr-web-1): the session
//! keeper's browser holds each user's session and renews it; this task
//! writes the renewed cookies back to the database, where every signed-in
//! fetch reads them (`viewer_credentials`), so nothing else changes.
//!
//! - At startup every stored cookie is handed to the keeper.
//! - Saving cookies in Settings hands the new ones over; removing them
//!   drops the session ([`keep_saved_cookie`], [`forget_removed_cookie`]).
//! - Every [`KEEP_INTERVAL`] each kept session's cookies are read back and
//!   stored when they changed. A session YouTube signed out is recorded as
//!   an expired cookie (Settings shows it) and dropped.
//!
//! Log lines name the user id only, never a cookie.
use std::collections::HashMap;
use std::time::Duration;

use extractor::{Extractor, KeptSession, SessionKeeper};
use uuid::Uuid;

use crate::config::ApiState;

/// How often the kept sessions' cookies are written back. The browser
/// renews them about every 10 minutes; a write-back well inside that keeps
/// the database copy (what a restart seeds from) current.
pub const KEEP_INTERVAL: Duration = Duration::from_secs(3 * 60);

/// Hands every stored cookie to `keeper`, then writes the renewed cookies
/// back every [`KEEP_INTERVAL`], until the process ends. A no-op when the
/// cookie feature is off.
pub fn spawn_session_keep<E>(state: ApiState<E>, keeper: SessionKeeper)
where
    E: Extractor + Send + Sync + 'static,
{
    tokio::spawn(async move {
        let Some((database, key)) = state.youtube_cookies.database_and_key(&state) else {
            return;
        };
        match database.youtube_cookie_users().await {
            Ok(users) => {
                for user in users {
                    let cookie = match database.youtube_cookie(&key, user).await {
                        Ok(Some(cookie)) => cookie,
                        Ok(None) => continue,
                        Err(error) => {
                            warn(&format!("could not read user {user}'s cookies: {error}"));
                            continue;
                        }
                    };
                    match keeper.hold(&user.to_string(), cookie.expose()).await {
                        Ok(()) => info(&format!("keeping user {user}'s session")),
                        Err(error) => warn(&format!(
                            "could not take over user {user}'s session: {error}"
                        )),
                    }
                }
            }
            Err(error) => warn(&format!("could not list the stored cookies: {error}")),
        }
        let mut written: HashMap<String, String> = HashMap::new();
        let mut failing = false;
        loop {
            tokio::time::sleep(KEEP_INTERVAL).await;
            for owner in keeper.owners().await {
                let Ok(user) = Uuid::parse_str(&owner) else {
                    continue;
                };
                match keeper.cookie(&owner).await {
                    Ok(Some(KeptSession::Cookie(cookie))) => {
                        failing = false;
                        if written.get(&owner) == Some(&cookie) {
                            continue;
                        }
                        match database.refresh_youtube_cookie(&key, user, &cookie).await {
                            Ok(true) => {
                                info(&format!("stored user {user}'s renewed cookies"));
                                state.youtube_cookies.note_renewed(user);
                                written.insert(owner, cookie);
                            }
                            // Removed meanwhile: stop keeping it.
                            Ok(false) => {
                                written.remove(&owner);
                                keeper.release(&owner).await;
                            }
                            Err(error) => {
                                warn(&format!("could not store user {user}'s cookies: {error}"));
                            }
                        }
                    }
                    Ok(Some(KeptSession::SignedOut)) => {
                        warn(&format!(
                            "YouTube signed user {user}'s session out; they need to save new cookies"
                        ));
                        if let Err(error) = database
                            .record_youtube_cookie_test(user, db::YouTubeCookieTest::Expired)
                            .await
                        {
                            warn(&format!(
                                "could not record user {user}'s expired cookies: {error}"
                            ));
                        }
                        written.remove(&owner);
                        keeper.release(&owner).await;
                    }
                    Ok(None) => {
                        written.remove(&owner);
                    }
                    Err(error) => {
                        // One line per failing streak: a broken browser
                        // must not fill the journal.
                        if !failing {
                            warn(&format!("the session keeper's browser failed: {error}"));
                        }
                        failing = true;
                    }
                }
            }
        }
    });
}

/// After `user` saved cookies: the keeper takes the new session over (in
/// the background; starting the browser takes seconds).
pub(crate) fn keep_saved_cookie<E>(state: &ApiState<E>, user: Uuid, cookie: &str) {
    state.youtube_cookies.forget_renewed(user);
    // An answer fetched with the old cookies is not handed on.
    state.youtube_cookies.player_handoff.forget(user);
    state.youtube_cookies.kept_answers.forget(user);
    let Some(keeper) = state.youtube_cookies.keeper().cloned() else {
        return;
    };
    let cookie = cookie.to_owned();
    tokio::spawn(async move {
        match keeper.hold(&user.to_string(), &cookie).await {
            Ok(()) => info(&format!("keeping user {user}'s session")),
            Err(error) => warn(&format!(
                "could not take over user {user}'s session: {error}"
            )),
        }
    });
}

/// After `user` removed their cookies: the keeper drops the session.
pub(crate) fn forget_removed_cookie<E>(state: &ApiState<E>, user: Uuid) {
    state.youtube_cookies.forget_renewed(user);
    state.youtube_cookies.player_handoff.forget(user);
    state.youtube_cookies.kept_answers.forget(user);
    let Some(keeper) = state.youtube_cookies.keeper().cloned() else {
        return;
    };
    tokio::spawn(async move { keeper.release(&user.to_string()).await });
}

/// One warn line on stderr (the journal).
fn warn(message: &str) {
    log_line("WARN", message);
}

/// One info line on stderr (the journal).
fn info(message: &str) {
    log_line("INFO", message);
}

fn log_line(level: &str, message: &str) {
    let timestamp = time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default();
    eprintln!("{timestamp} {level} session keeper: {message}");
}
