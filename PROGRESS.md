# PROGRESS

## State
VOD chat replay is done (twitch-vod-chat): `/ui/tw/v/{id}` carries a replay
chat panel fed by `GET /x/chat/twitch/vod/{id}` (no-auth GQL persisted query
`VideoCommentsByOffsetOrCursor`, our `o<seconds>` cursor, 90 s page cache),
with chat.js syncing messages to the `<video>` clock. Live chat (twitch-chat
2b/3) is complete read-only, badges always `{}` (no public no-auth badge
endpoint). Sending is not implemented; Twitch never appears in the
Piped-compatible API. cleanup-3 split subscriptions.rs and sources/twitch.rs
into named modules (pure moves); player.js/chat.js stayed whole — player.js's
mini split shipped in 5f-1 (player-mini.js) and both JS files share one
stateful IIFE, so a pure-move split is not possible.

## Next
Sending chat via device-code login (owner must register a Twitch app first).
Facts for sending: the chat
client lives in `crates/sources/src/twitch/chat.rs` (read-only IRC today);
credentials would be per-user OAuth like the Twitch follows import;
`docs/inventory/twitch-chat.md` has the hub/panel/SSE inventory.
After that, whatever PLAN.md lists next.
