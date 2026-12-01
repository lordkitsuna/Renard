# PROGRESS

## State
yt-sabr-2 is done: the `sabr` crate now also drives a live SABR session
(`session.rs` + `transport.rs`) — request, UMP part decoding, segments as a
byte stream with seek, policy backoff, URL rotation and typed errors
(docs/inventory/sabr-wire.md "Session driver"). The live net test answered
the step's question: **anonymous SABR works without a PO token** (both SABR
inputs come from a fresh, uncached player response only; responses use
Content-Type `application/vnd.yt-ump`). Plain adaptive URLs still work too,
so the canary is still far from firing; the wire is ready for the player to
use it.

## Next
yt-sabr-3 — wire the session driver into the playback path behind a config
flag (`player.sabr_enabled`, default off): /streams offers a SABR source,
the watch page uses it when enabled, plain URLs remain the fallback
(docs/research/yt-auth-sabr.md §4). The yt-auth-1..4 cookie track and
Twitch chat send UI (twitch-send-2) + readiness-3 web UI gaps remain
queued.
