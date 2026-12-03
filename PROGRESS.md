# PROGRESS

## State
yt-sabr-3c is done: the default (non-SABR) playback path is browser-verified
end to end (`net_playback_default_path` + tests/browser/playback_check.cjs:
/streams, byte-range /x/dash, proxy ranges, Shaka playback + muted-retry,
byte-level MSE append). The old /ui/watch AbortError was not reproducible
(0 console errors). New known gap: WebM formats in /x/dash have no usable
DASH index (READINESS "Should fix soon" 8; the check fails by design when
YouTube serves them). SABR live media push is still the open blocker
(yt-sabr-3d evidence), with yt-sabr-4a's PO-token wiring waiting live.
## Next
yt-sabr-4b: live SABR validation with the botguard sidecar binary (MWEB
then desktop client, `prefer_sabr` on; validation tests `net_botguard_*` +
`net_sabr_http_end_to_end`); then yt-patch-1, then yt-auth-1..4.
