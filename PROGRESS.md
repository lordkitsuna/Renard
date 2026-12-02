# PROGRESS

## State
yt-sabr-3b2 is largely done: a PREPARATION-shaped first request (no
`media_start_time_ms`) makes YouTube push FIM + init + `sidx` for the
formats it selects, `segment_index.rs` turns that index into a complete
1..N timeline before any media, `net_sabr_http_end_to_end` reaches
"MPD with 38 video + 22 audio rows, both inits served, first segments
valid", and media segments are anchored onto the seeded rows by the
media header's byte offset. The one open gap: YouTube goes silent after
the opening push, so a segment past it currently 504s; a demand-seek
policy (seek to the start time of any segment past the cached frontier)
is implemented but not yet verified live.

## Next
yt-sabr-3b2b: one live run of `net_sabr_http_end_to_end` (kept
`#[ignore]` with this reason) against the demand-seek policy — if
seek-to-frontier does not make YouTube stream from there, instead
advance the reported `playerTimeMs` to the serving frontier on each
request (pretend playback) and drop the seek. Evidence + full analysis:
docs/inventory/sabr-wire.md "Forward-playback gap (3b2)". yt-sabr-3c
then adds the browser/LibreTube-style playback check. The yt-auth-1..4
cookie track and Twitch chat send UI (twitch-send-2) + readiness-3 web
UI gaps remain queued.
