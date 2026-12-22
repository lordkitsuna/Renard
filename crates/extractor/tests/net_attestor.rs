//! Live test of the visitor attestor (web-2): a real Chromium opens a
//! watch page and the attestor keeps its visitor only when the page's own
//! playback was trusted. Needs `RENARD_CHROMIUM_BIN` (a Chromium or
//! Chrome binary); without it the test passes as a no-op. With
//! `RENARD_XVFB_BIN` Chromium runs headful on its own Xvfb display (the
//! reliable setup); without it, headless, which YouTube mostly refuses,
//! so a refusal only fails the test in the Xvfb setup.

use std::path::PathBuf;

use extractor::{AttestError, Attestor};

#[tokio::test]
#[ignore = "network: opens youtube.com in a headless Chromium"]
async fn net_attestor_attests_a_visitor() {
    let Some(chromium) = std::env::var_os("RENARD_CHROMIUM_BIN") else {
        eprintln!("RENARD_CHROMIUM_BIN unset: attestor test skipped");
        return;
    };
    let work = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("attestor");
    let xvfb = std::env::var_os("RENARD_XVFB_BIN").map(PathBuf::from);
    let headful = xvfb.is_some();
    let attestor = Attestor::new(PathBuf::from(chromium), xvfb, work.clone());
    match attestor.attest().await {
        Ok(()) => {
            let visitor_data = attestor.visitor_data().expect("an attested visitor");
            assert!(visitor_data.len() > 10, "visitor data too short");
        }
        // A bot check on this address is YouTube's choice, not a bug: the
        // attestor must report it typed and keep no visitor.
        Err(AttestError::Blocked(status)) => {
            eprintln!("address blocked by YouTube ({status}); nothing attested");
            assert_eq!(attestor.visitor_data(), None);
        }
        Err(AttestError::Untrusted) if !headful => {
            eprintln!("headless run refused by YouTube (expected often); nothing attested");
            assert_eq!(attestor.visitor_data(), None);
        }
        Err(error) => panic!("attestation failed: {error}"),
    }
    let left = std::fs::read_dir(&work).map_or(0, Iterator::count);
    assert_eq!(left, 0, "a throwaway profile was left behind");
}
