# PROGRESS

## State
yt-sabr-4a is done: the optional `rustypipe-botguard` sidecar is wired
(explicit `[youtube.botguard] bin` only, never auto-detected), content PO
tokens minted per video flow into every SABR request (streamerContext f2)
and the `pot=` init-range fallbacks, `[proxy.sabr] player_client`
(mweb|desktop) picks the SABR player fetch with matching session identity,
and tokens are redacted everywhere (`PoToken` in model, `serde(skip)`).
A missing/broken sidecar degrades to the previous no-token IOS behaviour
with one warning. All offline-tested with a fake-botguard fixture; the
live runs never ran (tests `#[ignore]`). Serving layer unchanged and
offline-green; `prefer_sabr` still off, plain `/streams` unaffected.

## Next
yt-sabr-4b: live validation of the token path — obtain the
rustypipe-botguard binary manually, then run the ignored `net_botguard_*`
tests (RUSTPIPED_BOTGUARD_BIN set) and a real SABR session with
`player_client = "mweb"`, then `desktop`, `prefer` on (the
`net_sabr_http_end_to_end` blocker, docs/READINESS.md item 2). Then
yt-sabr-3c: browser + LibreTube-style player check against the byte-range
`/x/dash` manifest (non-SABR path). After that: yt-patch-1, then
yt-auth-1..4.
