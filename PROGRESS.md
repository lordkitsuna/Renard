# PROGRESS

## State
yt-sabr-3d is done except the live media push itself: the SABR request now
matches the verified reference client — same Innertube identity as the
player response (IOS), active tracks in field 2, full playback
ClientAbrState, playback state from rn 1, buffered ranges — and three live
runs still see only prep parts + inits, never a media part, so
`net_sabr_http_end_to_end` still 504s (ignored, reason rewritten).
Protection status is 1 (ok), and the server parses our selection (cross-
identity attempts get `sabr.no_audio_selected`), so the leading hypothesis
is session attestation. The serving layer (manifest, signed routes, Range,
cache) is complete and offline-green; `prefer_sabr` stays off, plain
`/streams` unaffected. Evidence: docs/inventory/sabr-wire.md "yt-sabr-3d".

## Next
PO-token follow-up first (yt-sabr-4): mint/attach an attestation-backed
PO token to the SABR session (protection status 1 + zero media push for
every verified request shape points at attestation, not shape). Then
yt-sabr-3c: browser + LibreTube-style player check against the byte-range
`/x/dash` manifest (non-SABR path). After that: yt-patch-1, then
yt-auth-1..4.

