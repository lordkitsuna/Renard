# PROGRESS

## State
yt-sabr-3a is done: the `sabr` crate gained a random-access stream layer
(`stream.rs`) on top of the session driver — per-format init cache, segment
timeline derived from media headers (no sidx parse), LRU byte cache with
seek-based refill, per-request timeouts, and a keyed `SabrStreamTable` with
single-flight open and idle sweep (policy + limits in
docs/inventory/sabr-wire.md). Nothing outside `crates/sabr` changed: no
routes, manifest or UI use it yet. The net test proves real random access
on dQw4w9WgXcQ (init + first segments + a seek to 2:30 served by a
re-estimated seek request).

## Next
yt-sabr-3b — playback wiring on `SabrStreamTable`: manifest generation and
the `/x/dash` + proxy routes that serve init/segment bytes from the table,
plus the LibreTube `/streams` wiring behind the `player.sabr_enabled` flag
(default off; plain URLs remain the fallback). yt-sabr-3c then adds the
end-to-end playback tests + browser playback check. The yt-auth-1..4 cookie
track and Twitch chat send UI (twitch-send-2) + readiness-3 web UI gaps
remain queued.
