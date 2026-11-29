# PROGRESS

## State
youtube-chat-1 is done: an anonymous, read-only YouTube live chat and chat
replay reader in `crates/sources/src/youtube_chat/` (client + pure
`parse_actions` + clamped poll loop) producing the same `model::chat`
events as the Twitch reader; `ChatEmote` gained an optional direct image
`url`. Nothing is wired to routes/hub/UI yet. Live Twitch chat is complete
read-only (with BTTV/FFZ/7TV assets); Twitch sending is still unimplemented
and needs a registered Twitch app.

## Next
youtube-chat-2: generalise the chat hub and add the SSE route
`/x/chat/youtube/{videoId}` plus the chat panel on the watch page of live
streams (chat.js). Facts: the source API is
`YoutubeChatClient::{open, open_replay}` in
`crates/sources/src/youtube_chat/` (same event/handle shape as
`connect_chat`); the hub is `crates/api/src/chat_hub.rs` and the Twitch SSE
route pattern is `7ecb3dc twitch-chat-2a`; inventory in
`docs/inventory/youtube-chat.md`. After that: Twitch sending via device-code
login once the owner has registered a Twitch app.
