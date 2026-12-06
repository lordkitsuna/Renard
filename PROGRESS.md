# PROGRESS

## State
yt-sabr-4d (12-06, cloud session; live runs on the MacBook VM): web-client
SABR plays end to end with botguard — `net_sabr_http_end_to_end` passes for
MWEB (VP9 360p) and desktop (VP9 up to 2160p), Opus audio: manifest,
inits, segments, range, seek. Fixes: format pinning + cold-start adoption, field 2 limited to
initialized formats, SABR context echo (57/59, desktop), drive deferral,
and a stream waiter that spun after its first wake-up and starved the
session. Default playback (plain /streams, byte-range /x/dash,
`prefer_sabr` off) is unchanged.
yt-patch-1 (12-06): vendored rustypipe can carry a per-user YouTube
cookie on a single query (patch 11), isolated from the client-wide login.
Not wired into rustpiped yet.
## Next
yt-auth-1 (per-call credentials through the Extractor/Source traits),
then yt-auth-2 (needs the owner's schema approval), yt-auth-3, yt-auth-4.
Optional SABR follow-ups: cache the Deobfuscator per player (~0.3 s per
web player request), a browser run of `/ui/watch` with `prefer_sabr` on.
