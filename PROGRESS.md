# PROGRESS

## State
yt-sabr-4c (12-06, cloud session; live SABR runs on the MacBook VM): the
web-family SABR path now works up to media: player-JS solved by the
vendored yt-dlp-ejs solver (QuickJS, rquickjs 0.15), SABR-only responses
keep their formats, the SABR URL `n` is transformed, WebM Cues are parsed.
An MWEB + PO-token session gets inits, Cues timelines and real media
pushes. Not yet playable end to end: YouTube ramps from its cold-start
format (243) to a higher one (271), so the manifest's format stops after
segment 1-2. Default playback (plain /streams, byte-range /x/dash) is
unaffected.
## Next
yt-sabr-4d: pin the SABR session's active video/audio format (field 2,
16/17, reported viewport/resolution/bandwidth) to the format the player
requests, so YouTube keeps pushing the manifest's formats; then rerun
net_sabr_http_end_to_end (MWEB, then desktop) on the MacBook. Then
yt-patch-1, yt-auth-1..4.
