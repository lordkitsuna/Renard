# PROGRESS

## State
yt-sabr-3b2b is done except the live media push itself: the stream
layer now demands forward segments with frontier re-drives instead of
seeks (offline-tested), requests carry `media_start_time_ms` explicitly
after init, and `net_sabr_http_end_to_end` still 504s on the FIRST
video segment in three live runs — YouTube answers prep parts (35/42/20-22)
and never a non-init media part, whatever request shape we send. The
serving layer (manifest, signed routes, Range, cache) is complete and
offline-green; `prefer_sabr` stays off, plain `/streams` unaffected.
Evidence and open hypotheses: docs/inventory/sabr-wire.md "yt-sabr-3b2b".

## Next
yt-sabr-3c: browser + LibreTube-style player check against the
byte-range `/x/dash` manifest (non-SABR path), then a SABR follow-up
owning the media-push trigger (capture what a real player sends when
the push starts — part types/fields only, per sabr-wire hygiene).
After that: yt-patch-1, then yt-auth-1..4.
