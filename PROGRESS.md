# PROGRESS

## State
Main on `main`, up to date through twitch-chat-1: a tested anonymous Twitch chat reader
now lives in the sources layer (`sources::connect_chat`/`TwitchChat` + `parse_irc_line`,
shared `model::chat::ChatEvent` types; `tokio-tungstenite` with native-tls is the one new
dependency). It is library-only: no routes, UI or migration yet. Final validation Nov 27:
db 343/343, network 52/52 (incl. the 2 new `net_twitch_chat_*`), regular suite 950 passed /
0 failed / 395 ignored. Gotchas and rules live in `docs/DECISIONS.md` and
`docs/inventory/*.md` (chat: `docs/inventory/twitch-chat.md`).

## Next
1. **twitch-chat-2**: relay hub fan-out over `sources::connect_chat` + SSE route
   `/x/chat/twitch/{login}` + a chat box attached to the `twitch.js` live island
   (pages already carry `data-twitch-login`). Later follow-ups: emotes/badges rendering,
   BTTV/FFZ/7TV overlays, VOD chat replay, device-code authenticated sending.
2. Cleanup part 3: the `subscriptions.rs` split.
