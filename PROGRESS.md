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
yt-patch-1 + yt-auth-1 (12-06): a per-user YouTube cookie can ride on a
single fetch (rustypipe patch 11; `Extractor::streams_with_credentials`),
isolated from shared caches and the shared circuit breaker. Not wired
into any route yet (no stored cookies until yt-auth-2).
## Next
yt-auth-2: encrypted per-user cookie storage — needs the owner's approval
of the `yt_accounts` schema (docs/research/yt-auth-sabr.md). Then
yt-auth-3 (settings UI, "Test my cookies"), yt-auth-4 (fallback).
Optional SABR follow-ups: cache the Deobfuscator per player (~0.3 s per
web player request), a browser run of `/ui/watch` with `prefer_sabr` on.
