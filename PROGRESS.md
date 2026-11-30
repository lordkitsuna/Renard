# PROGRESS

## State
readiness-1 is done: a report-only first-deploy audit of main, written up in
`docs/READINESS.md` (Blockers: the INSTALL.md first-user example omits
`--admin`; Should-fix: `/clips` gap, `/search` filter subset, `/channels/tabs`
data-format divergence, error-body shape, no logging beyond startup lines, no
`--version`/config-check). Route compatibility: 45/54 Piped rows compatible,
2 with documented differences, 6 not built by decision, 1 missing. No product
code changed. Before that: twitch-send-1 (Twitch chat sending backend) is done;
no chat UI yet.

## Next
Owner review of `docs/READINESS.md` (fix the Blocker(s) first). Then
twitch-send-2: the web UI for Twitch chat sending — a "link Twitch" flow on the
account page (user code + countdown, polling `/x/twitch/link/{linkId}` until
`linked`) and a send box under the Twitch chat panel. Facts: routes and JSON
shapes in `crates/api/src/x_chat_twitch.rs` (camelCase; poll statuses
pending/slow_down/expired/failed/linked; 429+Retry-After pacing); extension
`chatSend` in `/config` tells the UI whether the feature exists; inventory in
`docs/inventory/twitch-chat.md`.
