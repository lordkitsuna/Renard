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
yt-patch-1, yt-auth-1, yt-auth-2 (12-06): a per-user YouTube cookie can
be stored encrypted (`youtube_accounts`, bound to the user) and ride on a
single fetch (rustypipe patch 11; `Extractor::streams_with_credentials`),
isolated from shared caches and the shared circuit breaker. Not wired
into config or routes yet.
yt-auth-3 (12-06): users can paste, test and remove their own YouTube
cookies (`/x/youtube/cookies`, `/ui/settings`). Nothing uses them for
playback yet.
## Next
yt-auth-4: when an anonymous `/streams` fetch hits a login/bot wall, retry
once with the requesting user's stored cookies (no shared caching of the
result). Open question for it: browser-client answers are often SABR-only,
so the signed-in result may have to be served through the SABR path.
Optional SABR follow-ups: cache the Deobfuscator per player, a browser run
of `/ui/watch` with `prefer_sabr` on.
