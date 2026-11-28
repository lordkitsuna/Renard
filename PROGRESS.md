# PROGRESS

## State
VOD chat replay is done (twitch-vod-chat): `/ui/tw/v/{id}` carries a replay
chat panel fed by `GET /x/chat/twitch/vod/{id}` (no-auth GQL persisted query
`VideoCommentsByOffsetOrCursor`, our `o<seconds>` cursor, 90 s page cache),
with chat.js syncing messages to the `<video>` clock. Live chat (twitch-chat
2b/3) is complete read-only, badges always `{}` (no public no-auth badge
endpoint). Sending is not implemented; Twitch never appears in the
Piped-compatible API.

## Next
Sending chat via device-code login (owner must register a Twitch app first),
then cleanup part 3 (subscriptions.rs split). Facts for sending: the chat
client lives in `crates/sources/src/twitch/chat.rs` (read-only IRC today);
credentials would be per-user OAuth like the Twitch follows import;
`docs/inventory/twitch-chat.md` has the hub/panel/SSE inventory.
