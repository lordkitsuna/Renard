# PROGRESS

## State
The Twitch live-chat panel (twitch-chat-2b) is in: read-only chat on
`/ui/tw/{login}` (live and offline pages) fed by the existing
`GET /x/chat/twitch/{login}` SSE route, rendered by `crates/web/assets/chat.js`
(textContent-only, 200-node cap, emotes through the image proxy when the
instance is unsigned). Sending, badges and third-party emotes are not
implemented; Twitch never appears in the Piped-compatible API.

## Next
twitch-chat-3: render the badge list already carried in each message node's
`data-badges` (Twitch badge CDN through the image proxy), and BTTV/FFZ/7TV
emote overlay. After that: VOD chat replay, then sending via device-code
login, then cleanup part 3. Facts for the badge step: message nodes carry
`data-badges` (JSON `[{name,version}]`, set by chat.js); `docs/inventory/
twitch-chat.md` has the panel's behaviour and security rules; the proxy
allow-list lives in `crates/proxy/src/proxy_config.rs`.
