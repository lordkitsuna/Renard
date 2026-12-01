# PROGRESS

## State
yt-sabr-3b is done: the SABR HTTP layer over the 3a stream table — signed
per-segment proxy routes `/proxy/sabr/{sid}/{format}/init|{seq}`, the
static `SegmentList` MPD at `/x/dash/{id}.mpd` (SABR branch behind
`[proxy.sabr] prefer` / SABR-only videos), sid + session table with sweep,
owner bucketing, init fallback via plain-URL range GETs, plus `/streams`
`dash` wiring. All of it is unit/fixture/route-tested. The open gap: a
live YouTube session delivers no timed, init-reachable format (no init,
one timing-less segment part per format), so real playback is not proven —
`net_sabr_http_end_to_end` reproduces it and is marked known failing.

## Next
yt-sabr-3b2: live SABR timeline/init so /x/dash plays — make the session
side get init segments and a timed media flow from real YouTube (see
docs/inventory/sabr-wire.md "Live observations" + the 3a net test that
once did get init+segments). yt-sabr-3c then adds the browser playback
check. The yt-auth-1..4 cookie track and Twitch chat send UI
(twitch-send-2) + readiness-3 web UI gaps remain queued.
