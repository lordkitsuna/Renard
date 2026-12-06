# PROGRESS

## State
yt-sabr-4b (12-06, cloud session; the desktop builders are offline) ran the
PO-token path live with the pinned `rustypipe-botguard` v0.1.2: the binary
works (version probe + content token pass), but no web-family (MWEB or
desktop) SABR session can start, because the vendored rustypipe 0.11.4
deobfuscator cannot read YouTube's current player JS ("could not extract
sig fn name"; upstream has no fix). Fixed on the way: with botguard
configured, every plain `/streams` call failed (rustypipe put the desktop
client first and a deobfuscation error does not fall through); the plain
path is now pinned to [Ios, Tv]. Default playback (plain `/streams`,
byte-range `/x/dash`) is unaffected and browser-verified (yt-sabr-3c).
## Next
yt-sabr-4c (needs the owner's go-ahead): a maintained player-JS challenge
solver (n + sig) for the web-family clients, likely the yt-dlp-ejs solver
bundle run in the rquickjs engine rustypipe already links; then rerun
`net_botguard_*` and `net_sabr_http_end_to_end` with MWEB, then desktop.
Then yt-patch-1, yt-auth-1..4.
