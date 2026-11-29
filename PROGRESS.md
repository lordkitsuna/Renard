# PROGRESS

## State
twitch-send-1 is done: Twitch chat sending backend — device-code account
linking (`/x/twitch/link/*`), encrypted per-user tokens in the new
`twitch_accounts` table, `POST /x/chat/twitch/{login}/send` via Helix behind
the `TwitchChatSend` seam, per-user send limiter, `chatSend` extension, and
the optional `[twitch] token_key` config (linking is 503-disabled without a
key). No UI yet.

## Next
twitch-send-2: the web UI for it — a "link Twitch" flow on the account page
(user code + countdown, polling `/x/twitch/link/{linkId}` until `linked`)
and a send box under the Twitch chat panel. Facts: routes and JSON shapes in
`crates/api/src/x_chat_twitch.rs` (camelCase; poll statuses pending/slow_down/
expired/failed/linked; 429+Retry-After pacing); extension `chatSend` in
`/config` tells the UI whether the feature exists; inventory in
`docs/inventory/twitch-chat.md`.
