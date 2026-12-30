//! PO-token refresh during a SABR session (web-1).
//!
//! YouTube's web player answers STREAM_PROTECTION_STATUS 2 ("attestation
//! pending") or 3 ("rejected") mid-stream and expects the client to mint
//! a new PO token and carry on; googlevideo (SabrStream.ts, 2026-12) does
//! exactly that: the media of the answer is kept, a new token is minted,
//! the next request carries it, and only status 3 counts toward giving up
//! (after `max_retries`, or 5 when the server sends none). googlevideo
//! mints in the background; here the driver awaits the mint right before
//! its next request (botguard: ~24 ms with a snapshot, ~1 s cold), which
//! keeps the order deterministic: every refusal after a mint judges the
//! new token, and several refusals in one answer count once.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

/// Mints a fresh PO token (decoded bytes, see [`crate::po_token_bytes`])
/// for the session's content, or `None` when minting failed. Implementors
/// bind the token themselves (googlevideo binds it to the video id) and
/// must not return a cached token: the server just refused that one.
pub trait PoTokenSource: Send + Sync {
    /// One mint. Never logs the token.
    fn mint(&self) -> Pin<Box<dyn Future<Output = Option<Vec<u8>>> + Send + '_>>;
}

/// The rejection budget when the server sends `max_retries` 0 (as
/// googlevideo: `sps.maxRetries || 5`).
const DEFAULT_MAX_REJECTS: i32 = 5;

/// Status-2 answers tolerated without one status 1 in between: googlevideo
/// has no bound, but a server that never stops answering "pending" must
/// not keep a session alive forever.
const MAX_PENDING_IN_A_ROW: u32 = 20;

/// The longest the driver waits for one mint before treating it as
/// failed (the request then goes out with the old token). Botguard's own
/// hard call timeout is 10 s (`extractor::botguard::BOTGUARD_CALL_TIMEOUT`;
/// a mint takes ~24 ms warm, ~1 s cold); twice that leaves room for a
/// source that waits on something else first, and a stuck source no
/// longer stalls the stream.
pub(crate) const MINT_TIMEOUT: Duration = Duration::from_secs(20);

/// What the session does with a status 2 or 3.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RefreshVerdict {
    /// Keep streaming; the next request carries a new token.
    Continue,
    /// The budget is spent: end the session with the protection error.
    GiveUp,
}

/// Per-session refresh state, owned by the driver.
pub(crate) struct TokenRefresh {
    source: Arc<dyn PoTokenSource>,
    /// A refusal arrived since the last mint: mint before the next request.
    needed: bool,
    /// Status-3 answers counted so far (googlevideo never resets this).
    rejects: i32,
    pending_in_a_row: u32,
}

impl TokenRefresh {
    pub(crate) fn new(source: Arc<dyn PoTokenSource>) -> Self {
        Self {
            source,
            needed: false,
            rejects: 0,
            pending_in_a_row: 0,
        }
    }

    /// Status 1: the token is accepted, the "pending" run is over.
    pub(crate) fn on_ok(&mut self) {
        self.pending_in_a_row = 0;
    }

    /// Status 2 or 3 from the server. A refusal while a mint is already
    /// due (a second status part in the same answer) is not counted again.
    pub(crate) fn on_refused(&mut self, status: i32, max_retries: i32) -> RefreshVerdict {
        if self.needed {
            return RefreshVerdict::Continue;
        }
        if status == 3 {
            self.rejects += 1;
            let budget = if max_retries > 0 {
                max_retries
            } else {
                DEFAULT_MAX_REJECTS
            };
            if self.rejects >= budget {
                return RefreshVerdict::GiveUp;
            }
        } else {
            self.pending_in_a_row += 1;
            if self.pending_in_a_row > MAX_PENDING_IN_A_ROW {
                return RefreshVerdict::GiveUp;
            }
        }
        self.needed = true;
        RefreshVerdict::Continue
    }

    /// Mints when a refusal asked for it; the new token for the next
    /// request, or `None` (nothing due, or the mint failed: the request
    /// goes out with the old token and the server judges again). A mint
    /// that takes longer than [`MINT_TIMEOUT`] counts as failed.
    pub(crate) async fn mint_if_needed(&mut self) -> Option<Vec<u8>> {
        if !std::mem::take(&mut self.needed) {
            return None;
        }
        tokio::time::timeout(MINT_TIMEOUT, self.source.mint())
            .await
            .ok()
            .flatten()
            .filter(|token| !token.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct ReadySource;

    impl PoTokenSource for ReadySource {
        fn mint(&self) -> Pin<Box<dyn Future<Output = Option<Vec<u8>>> + Send + '_>> {
            Box::pin(async { Some(b"fresh".to_vec()) })
        }
    }

    /// One mint per refusal, none without one; a second refusal before
    /// the mint (same answer) is not counted again.
    #[tokio::test]
    async fn one_mint_per_refusal_and_repeats_in_one_answer_count_once() {
        let mut refresh = TokenRefresh::new(Arc::new(ReadySource));
        assert_eq!(refresh.mint_if_needed().await, None);
        assert_eq!(refresh.on_refused(3, 2), RefreshVerdict::Continue);
        assert_eq!(refresh.on_refused(3, 2), RefreshVerdict::Continue);
        assert_eq!(refresh.mint_if_needed().await, Some(b"fresh".to_vec()));
        assert_eq!(refresh.mint_if_needed().await, None);
        assert_eq!(refresh.on_refused(3, 2), RefreshVerdict::GiveUp);
    }

    struct StuckSource;

    impl PoTokenSource for StuckSource {
        fn mint(&self) -> Pin<Box<dyn Future<Output = Option<Vec<u8>>> + Send + '_>> {
            Box::pin(std::future::pending())
        }
    }

    /// A mint that never finishes gives up after `MINT_TIMEOUT` as a
    /// failed mint, and the next refusal asks for a mint again.
    #[tokio::test(start_paused = true)]
    async fn a_stuck_mint_times_out_as_a_failure() {
        let mut refresh = TokenRefresh::new(Arc::new(StuckSource));
        assert_eq!(refresh.on_refused(2, 1), RefreshVerdict::Continue);
        let started = tokio::time::Instant::now();
        assert_eq!(refresh.mint_if_needed().await, None);
        let waited = started.elapsed();
        assert!(
            waited >= MINT_TIMEOUT && waited < MINT_TIMEOUT + Duration::from_secs(1),
            "the mint is abandoned at the timeout, waited {waited:?}"
        );
        assert_eq!(refresh.mint_if_needed().await, None, "nothing due any more");
        assert_eq!(refresh.on_refused(2, 1), RefreshVerdict::Continue);
        assert!(refresh.needed, "a later refusal asks for a mint again");
    }

    /// `max_retries` 0 means a budget of 5 rejections.
    #[tokio::test]
    async fn the_budget_defaults_to_five() {
        let mut refresh = TokenRefresh::new(Arc::new(ReadySource));
        for round in 1..DEFAULT_MAX_REJECTS {
            assert_eq!(
                refresh.on_refused(3, 0),
                RefreshVerdict::Continue,
                "round {round}"
            );
            assert!(refresh.mint_if_needed().await.is_some());
        }
        assert_eq!(refresh.on_refused(3, 0), RefreshVerdict::GiveUp);
    }

    /// Status 2 does not spend the rejection budget, but an endless run of
    /// it does end; a status 1 resets the run.
    #[tokio::test]
    async fn pending_runs_are_bounded_and_reset_by_ok() {
        let mut refresh = TokenRefresh::new(Arc::new(ReadySource));
        for _ in 0..MAX_PENDING_IN_A_ROW {
            assert_eq!(refresh.on_refused(2, 1), RefreshVerdict::Continue);
            refresh.mint_if_needed().await;
        }
        refresh.on_ok();
        for _ in 0..MAX_PENDING_IN_A_ROW {
            assert_eq!(refresh.on_refused(2, 1), RefreshVerdict::Continue);
            refresh.mint_if_needed().await;
        }
        assert_eq!(refresh.on_refused(2, 1), RefreshVerdict::GiveUp);
    }
}
