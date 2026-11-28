# PROGRESS

## State
The Twitch live-chat panel is complete read-only (twitch-chat-2b + 3): chat
on `/ui/tw/{login}` via `GET /x/chat/twitch/{login}` SSE, plus badges and
BTTV/FFZ/7TV emotes via `GET /x/chat/twitch/{login}/assets` (server-side
proxied URLs, cached 10 min channel / 1 h global). No public no-auth Twitch
badge endpoint exists, so `badges` is always `{}` (rendering path plumbed).
Sending is not implemented; Twitch never appears in the Piped-compatible API.

## Next
twitch-chat-4: VOD chat replay (Twitch VOD chat GQL `/gql/v2`
`playerChat`/`chatLogsFrom`-style cursors → replay events fed to the same
chat.js renderer on `/ui/twitchvod/...`). Facts: chat.js already renders any
`ChatEvent` JSON and mounts on `data-chat-url`; assets are keyed by channel
login and already cached in `crates/api/src/chat_assets.rs`; GQL access goes
through `crates/sources/src/twitch/` with the shared client. After that:
sending via device-code login, then cleanup part 3.
