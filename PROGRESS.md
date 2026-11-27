# PROGRESS

## State
Main on `main`, up to date through twitch-chat-2a: the anonymous Twitch chat
reader (sources layer, twitch-chat-1) now has a fan-out hub `api::ChatHub`
(one shared upstream per channel, caps 50 channels / 200 viewers, 30 s idle
grace, 1→30 s backoff; injectable `ChatConnector` so tests need no network)
and the SSE route `GET /x/chat/twitch/{login}` (`event: chat` + camelCase
`ChatEvent` JSON, `chat` capability in `/config`; `/x/`-only). No web UI yet.
Final validation Nov 27: db 343/343, network 52/52, regular suite 964 passed /
0 failed / 395 ignored (100 binaries). Docs: `docs/inventory/twitch-chat.md`.

## Next
1. **twitch-chat-2b**: a chat box on the `twitch.js` live island
   (pages carry `data-twitch-login`) consuming `/x/chat/twitch/{login}` via
   EventSource, with emote images through the image proxy. Later follow-ups:
   badges, BTTV/FFZ/7TV overlays, VOD chat replay, device-code authenticated
   sending.
2. Cleanup part 3: the `subscriptions.rs` split.
