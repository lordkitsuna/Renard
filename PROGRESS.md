# PROGRESS

## State
readiness-2 is done (first-deploy fixes, logging, CLI, filter/tab acceptance — see
docs/READINESS.md marks). yt-research-1 is done: per-user YouTube sign-in + SABR research
(no product code). yt-sabr-1 is done: the pure SABR wire codec lives in the new `sabr`
crate (UMP framing, hand-written protobuf codec, request encode + response decode, all
field numbers verified — docs/inventory/sabr-wire.md); no network or routes yet.
Headline probes (2026-11-30): plain adaptive URLs still work on our IOS client (canary far
from firing), and YouTube already ships `serverAbrStreamingUrl` in the IOS response.

## Next
yt-sabr-2 — the SABR session driver (`crates/sabr/src/session.rs`): needs vendor patch
yt-patch-2 exposing `serverAbrStreamingUrl` + `videoPlaybackUstreamerConfig` from the
player response (see docs/research/yt-auth-sabr.md §3.2/§4). Owner decisions pending are
listed at the top of docs/research/yt-auth-sabr.md (schema, codec choice, test-request
policy, PO-tokens-out confirmation, UI risk copy). The yt-auth-1..4 cookie track and
Twitch chat send UI (twitch-send-2) + readiness-3 web UI gaps remain queued.
