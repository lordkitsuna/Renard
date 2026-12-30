//! The session keeper (sabr-web-1): keeps signed-in YouTube sessions
//! alive in a real browser, so the cookies Renard sends stay current.
//!
//! A signed-in browser renews its `__Secure-*PSIDTS` cookies through
//! `accounts.youtube.com/RotateCookies` every 10 minutes while a YouTube
//! page is open, and Google then refuses the old values: a cookie copy 17
//! minutes old was refused while a fresh one worked (measured 2026-12-24).
//! So a pasted cookie cannot last. The keeper runs one long-lived Chromium
//! (on its own Xvfb display, or headless) and gives each owner (a Renard
//! user) a browser context of their own: seeded with the user's pasted
//! cookies, with one YouTube page open that keeps renewing them. A seeded
//! context needs no sign-in: it was signed in and renewing within a
//! second of loading the page (2026-12-24). Callers read the current
//! cookies back with [`SessionKeeper::cookie`].
//!
//! The browser's profile is throwaway (cleared at every start): the
//! sessions themselves live in the contexts, and the caller keeps the
//! latest cookies (Renard writes them back to the database), so a restart
//! seeds the contexts again. Nothing here logs a cookie.
//!
//! Every DevTools command gets 30 seconds ([`crate::cdp::CALL_TIMEOUT`]):
//! a browser that does not answer in time is killed and the command
//! fails, and the next call starts a fresh browser seeded with every
//! session's last cookies, so a hung Chromium cannot stall cookie reads.
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::attestor::AttestError;
use crate::browser::Browser;

/// The page each owner's context keeps open.
const KEEP_URL: &str = "https://www.youtube.com/";
/// Cookies a signed-in YouTube jar always holds; without them the session
/// is signed out.
const SIGNED_IN_COOKIES: [&str; 2] = ["SAPISID", "__Secure-3PSID"];
/// Chromium flags for a page that must keep running unseen: timers in
/// background or hidden pages are throttled otherwise.
const KEEP_FLAGS: [&str; 3] = [
    "--disable-background-timer-throttling",
    "--disable-renderer-backgrounding",
    "--disable-backgrounding-occluded-windows",
];

/// What the keeper holds for one owner. `Debug` prints only the cookie
/// header's length: the value is the owner's YouTube login.
#[derive(Clone, PartialEq, Eq)]
pub enum KeptSession {
    /// The session's current cookies, as a `Cookie` header value.
    Cookie(String),
    /// The session's jar lost its sign-in cookies: YouTube signed it out.
    SignedOut,
}

impl std::fmt::Debug for KeptSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cookie(cookie) => f
                .debug_struct("Cookie")
                .field("cookie_len", &cookie.len())
                .finish(),
            Self::SignedOut => f.write_str("SignedOut"),
        }
    }
}

/// The long-lived browser that keeps owners' YouTube sessions renewed.
/// Cheap to clone; every clone drives the same browser.
#[derive(Clone)]
pub struct SessionKeeper {
    inner: Arc<Inner>,
}

struct Inner {
    chromium: PathBuf,
    xvfb: Option<PathBuf>,
    work_dir: PathBuf,
    /// The running browser and the owners' contexts. One lock: DevTools
    /// commands go over one connection, one at a time.
    running: tokio::sync::Mutex<State>,
}

#[derive(Default)]
struct State {
    browser: Option<Browser>,
    /// Owner → their context and the last cookies read from (or seeded
    /// into) it, kept to seed a new browser after a crash.
    held: HashMap<String, Held>,
    /// The running browser's profile was read from a held page and stated
    /// for the WEB requests ([`crate::keeper_profile`]).
    profile_stated: bool,
}

struct Held {
    /// The context id; empty while no browser runs it.
    context_id: String,
    last_cookie: String,
}

impl SessionKeeper {
    /// A keeper that runs `chromium` (on an Xvfb display of its own when
    /// `xvfb` is set) with a throwaway profile in `work_dir`. Nothing
    /// starts before the first [`SessionKeeper::hold`].
    #[must_use]
    pub fn new(chromium: PathBuf, xvfb: Option<PathBuf>, work_dir: PathBuf) -> Self {
        Self {
            inner: Arc::new(Inner {
                chromium,
                xvfb,
                work_dir,
                running: tokio::sync::Mutex::new(State::default()),
            }),
        }
    }

    /// Takes over `owner`'s session from `cookie` (a `Cookie` header
    /// value): a context of its own is seeded with it and opens YouTube.
    /// An earlier session of the same owner is dropped first.
    ///
    /// # Errors
    /// The browser could not be started or driven.
    pub async fn hold(&self, owner: &str, cookie: &str) -> Result<(), AttestError> {
        let mut state = self.inner.running.lock().await;
        self.ensure_browser(&mut state).await?;
        if let Some(old) = state.held.remove(owner) {
            dispose(&mut state, &old.context_id).await;
        }
        let context_id = open_context(&mut state, cookie).await?;
        state.held.insert(
            owner.to_owned(),
            Held {
                context_id,
                last_cookie: cookie.to_owned(),
            },
        );
        Ok(())
    }

    /// `owner`'s session as it is now, or `None` when the keeper does not
    /// hold one for them. A browser that died is started again and every
    /// session seeded from its last known cookies.
    ///
    /// # Errors
    /// The browser could not be started or driven.
    pub async fn cookie(&self, owner: &str) -> Result<Option<KeptSession>, AttestError> {
        let mut state = self.inner.running.lock().await;
        if !state.held.contains_key(owner) {
            return Ok(None);
        }
        self.ensure_browser(&mut state).await?;
        let Some(context_id) = state.held.get(owner).map(|held| held.context_id.clone()) else {
            return Ok(None);
        };
        let jar = match read_jar(&mut state, &context_id).await {
            Ok(jar) => jar,
            Err(error) => {
                // A dead browser: the next call starts a new one.
                if let Some(browser) = state.browser.take() {
                    browser.close().await;
                }
                return Err(error);
            }
        };
        let session = session_from_jar(&jar);
        if let (KeptSession::Cookie(cookie), Some(held)) = (&session, state.held.get_mut(owner)) {
            held.last_cookie.clone_from(cookie);
        }
        if !state.profile_stated
            && let Some(browser) = state.browser.as_mut()
            && let Some(profile) =
                crate::keeper_profile::read_profile(&mut browser.cdp, &context_id).await
        {
            rustypipe::client::set_browser_profile(profile);
            state.profile_stated = true;
        }
        // The profile read is optional, but a browser that hung on it is
        // replaced all the same; the jar read above already succeeded.
        drop_broken(&mut state).await;
        Ok(Some(session))
    }

    /// Stops keeping `owner`'s session (idempotent).
    pub async fn release(&self, owner: &str) {
        let mut state = self.inner.running.lock().await;
        if let Some(old) = state.held.remove(owner) {
            dispose(&mut state, &old.context_id).await;
        }
    }

    /// The owners whose sessions are kept.
    pub async fn owners(&self) -> Vec<String> {
        let state = self.inner.running.lock().await;
        state.held.keys().cloned().collect()
    }

    /// Starts the browser when none runs (or the running one stopped
    /// answering) and seeds every held session into it again.
    async fn ensure_browser(&self, state: &mut State) -> Result<(), AttestError> {
        if let Some(browser) = state.browser.as_mut() {
            let alive = browser
                .cdp
                .call(None, "Browser.getVersion", json!({}))
                .await
                .is_ok();
            browser.cdp.drop_events();
            if alive {
                return Ok(());
            }
            if let Some(browser) = state.browser.take() {
                browser.close().await;
            }
        }
        let profile = self.inner.work_dir.join("profile");
        let _ = tokio::fs::remove_dir_all(&profile).await;
        crate::browser::create_private_dir(&profile)
            .await
            .map_err(AttestError::Spawn)?;
        let browser = Browser::launch(
            &self.inner.chromium,
            self.inner.xvfb.as_deref(),
            &profile,
            &KEEP_FLAGS,
        )
        .await?;
        state.browser = Some(browser);
        state.profile_stated = false;
        let owners: Vec<(String, String)> = state
            .held
            .iter()
            .map(|(owner, held)| (owner.clone(), held.last_cookie.clone()))
            .collect();
        for (owner, cookie) in owners {
            let context_id = open_context(state, &cookie).await?;
            if let Some(held) = state.held.get_mut(&owner) {
                held.context_id = context_id;
            }
        }
        Ok(())
    }
}

/// One DevTools command on the running browser. A browser that did not
/// answer within the call timeout is killed (the next call starts a
/// fresh one) and the command fails.
async fn call(state: &mut State, method: &str, params: Value) -> Result<Value, AttestError> {
    let browser = state
        .browser
        .as_mut()
        .ok_or_else(|| AttestError::Devtools("the keeper's browser is not running".to_owned()))?;
    let result = browser.cdp.call(None, method, params).await;
    browser.cdp.drop_events();
    drop_broken(state).await;
    result
}

/// Kills the browser when its connection broke (a command timed out, or
/// the pipe closed), so the next call starts a fresh one.
async fn drop_broken(state: &mut State) {
    if state
        .browser
        .as_ref()
        .is_some_and(|browser| browser.cdp.is_broken())
        && let Some(browser) = state.browser.take()
    {
        browser.close().await;
    }
}

/// A new browser context seeded with `cookie`, with YouTube open in it.
async fn open_context(state: &mut State, cookie: &str) -> Result<String, AttestError> {
    let created = call(
        state,
        "Target.createBrowserContext",
        json!({ "disposeOnDetach": false }),
    )
    .await?;
    let context_id = created["browserContextId"]
        .as_str()
        .ok_or_else(|| AttestError::Devtools("no browserContextId".to_owned()))?
        .to_owned();
    call(
        state,
        "Storage.setCookies",
        json!({ "cookies": cookie_params(cookie), "browserContextId": context_id }),
    )
    .await?;
    call(
        state,
        "Target.createTarget",
        json!({ "url": KEEP_URL, "browserContextId": context_id }),
    )
    .await?;
    Ok(context_id)
}

/// Drops a context (best effort: a dead browser took it along anyway).
async fn dispose(state: &mut State, context_id: &str) {
    if context_id.is_empty() || state.browser.is_none() {
        return;
    }
    let _ = call(
        state,
        "Target.disposeBrowserContext",
        json!({ "browserContextId": context_id }),
    )
    .await;
}

/// The context's YouTube cookies: `(name, value)` pairs.
async fn read_jar(
    state: &mut State,
    context_id: &str,
) -> Result<Vec<(String, String)>, AttestError> {
    let result = call(
        state,
        "Storage.getCookies",
        json!({ "browserContextId": context_id }),
    )
    .await?;
    Ok(youtube_cookies(&result))
}

/// The `(name, value)` pairs of the youtube.com cookies in a
/// `Storage.getCookies` result.
#[must_use]
pub fn youtube_cookies(result: &Value) -> Vec<(String, String)> {
    let Some(cookies) = result["cookies"].as_array() else {
        return Vec::new();
    };
    cookies
        .iter()
        .filter(|cookie| {
            cookie["domain"]
                .as_str()
                .is_some_and(|domain| domain == "youtube.com" || domain.ends_with(".youtube.com"))
        })
        .filter_map(|cookie| {
            Some((
                cookie["name"].as_str()?.to_owned(),
                cookie["value"].as_str()?.to_owned(),
            ))
        })
        .collect()
}

/// A jar's session: its `Cookie` header, or [`KeptSession::SignedOut`]
/// when a sign-in cookie is missing.
#[must_use]
pub fn session_from_jar(jar: &[(String, String)]) -> KeptSession {
    let signed_in = SIGNED_IN_COOKIES.iter().all(|name| {
        jar.iter()
            .any(|(have, value)| have == name && !value.is_empty())
    });
    if !signed_in {
        return KeptSession::SignedOut;
    }
    let header = jar
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<_>>()
        .join("; ");
    KeptSession::Cookie(header)
}

/// `Storage.setCookies` parameters for a `Cookie` header value: every
/// cookie on youtube.com, secure, path `/` (a header carries no
/// attributes; YouTube's sign-in cookies are all secure). `__Host-`
/// cookies may not name a domain, so they are bound to the page's URL.
#[must_use]
pub fn cookie_params(cookie: &str) -> Vec<Value> {
    cookie
        .split(';')
        .filter_map(|pair| {
            let (name, value) = pair.trim().split_once('=')?;
            let name = name.trim();
            if name.is_empty() {
                return None;
            }
            Some(if name.starts_with("__Host-") {
                json!({ "name": name, "value": value.trim(), "url": KEEP_URL, "path": "/", "secure": true })
            } else {
                json!({ "name": name, "value": value.trim(), "domain": ".youtube.com", "path": "/", "secure": true })
            })
        })
        .collect()
}

#[cfg(test)]
#[path = "session_keeper_tests.rs"]
mod session_keeper_tests;
