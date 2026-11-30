# PROGRESS

## State
yt-sabr-1 is done: the pure SABR wire codec lives in the `sabr` crate (UMP framing,
hand-written protobuf codec, request encode + response decode — docs/inventory/sabr-wire.md).
yt-patch-2 is done: vendored rustypipe patch 8 exposes `serverAbrStreamingUrl`,
`videoPlaybackUstreamerConfig` and per-format `lastModified`/`xtags`, and `Streams` /
`PipedStream` carry them as `serde(skip)` fields, so the Piped JSON is unchanged and the
signed values never reach clients (docs/inventory/sabr-wire.md "Where the session inputs
come from"). Headline probe (2026-11-30): the anonymous Ios client supplies both SABR
inputs; plain adaptive URLs still work too (canary far from firing).

## Next
yt-sabr-2 — the SABR session driver (`crates/sabr/src/session.rs`): drive the
`serverAbrStreamingUrl` + `videoPlaybackUstreamerConfig` now exposed on `Streams` through
the `sabr` crate's wire codec (see docs/research/yt-auth-sabr.md §3.2/§4 and
docs/inventory/sabr-wire.md). Owner decisions pending are listed at the top of
docs/research/yt-auth-sabr.md (schema, codec choice, test-request policy, PO-tokens-out
confirmation, UI risk copy). The yt-auth-1..4 cookie track and Twitch chat send UI
(twitch-send-2) + readiness-3 web UI gaps remain queued.
