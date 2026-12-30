# Twitch chat (source layer + UI panel)

Status: twitch-chat-2b — parser + anonymous read client + hub + SSE route +
read-only live chat panel on `/ui/tw/{login}`. No sending yet. Nothing
Twitch-chat related reaches the Piped-compatible API.

## New dependency

`tokio-tungstenite` (workspace + crates/sources only),
`default-features = false, features = ["connect", "native-tls"]`: the chat
endpoint is a WebSocket and nothing in the tree speaks WebSocket client.
TLS: native-tls (openssl), exactly what reqwest's default features resolve
to on this platform; `native-tls`, `openssl` and `tokio-native-tls` were
already compiled in every build, so this adds **zero** new TLS crates.
(A rustls variant was tried first and rejected: the rustls/hyper-rustls
entries in Cargo.lock never activate for our targets, and tungstenite's
rustls feature wires no crypto provider — the net test panicked at
runtime demanding a provider install, which would have needed extra glue
or a real new dependency.) Only `tungstenite` joins the tree; its other
deps (tokio, futures-util, rand, sha1, data-encoding, httparse) were
already present.

## Model types (crates/model `model::chat`)

`ChatEvent` (externally tagged, camelCase):
- `Message`: id, tsMs, userId, login, displayName, color, badges
  (`{name, version}`), text, emotes (`{id, start, end}` — **inclusive
  code-point ranges into text**), replyTo, isAction.
- `Notice`: kind (`sub|resub|subgift|raid|announcement|other`), text
  (system message), user?
- `ClearChat` / `ClearMsg`: `ChatClearance { login?, messageId?, durationSecs? }`
  (`durationSecs: None` = permanent ban).
- `RoomState`: slowSeconds?, followersOnlyMinutes?, emoteOnly?, subsOnly?
  (only changed flags are set; 0 = off).
- `Connected` — connected; the guest nick was welcomed (`001`). A `ROOMSTATE`
  event follows for real channels.
- `Disconnected { reason }` — stream ended; reconnect is the caller's job.

## Parser (`sources::parse_irc_line`)

Pure `fn parse_irc_line(&str) -> Option<ChatEvent>`; never panics, `None`
for control/unparseable lines. Covers PRIVMSG (incl. `\x01` ACTION wrapper
→ isAction; the `\x01ACTION ` wrapper is stripped and emote ranges are
read against the stripped text, unshifted (audit 12-29; not checked
against a capture)), USERNOTICE (msg-id → kind, system-msg → text), CLEARCHAT
(ban/timeout; `msg-id=msg_deleted` maps to ClearMsg), CLEARMSG, ROOMSTATE.
IRCv3 tag escapes `\s \: \\ \r \n` decoded. Emote ranges are code-point
indices (validated against the text's char count; out-of-range dropped) —
never byte indices. PING is returned to the client layer (not as an event).

## Client (`sources::connect_chat`)

- `wss://irc-ws.chat.twitch.tv:443`, anonymous: `PASS SCHMOOPIIE`,
  `NICK justinfan<5 pseudo-random digits>` (nanos — no entropy needed),
  `CAP REQ :twitch.tv/tags twitch.tv/commands`, `JOIN #<login>`.
- Login validated against `^[a-z0-9_]{1,25}$` before any network use
  (CR/LF injection impossible).
- Answers PING (text and WebSocket ping frames) with Pong; sends nothing
  else. Emits `Connected` on the `001` welcome line (Twitch stays silent
  about `JOIN` for nonexistent logins, so the join ack cannot gate it); any
  NOTICE before that welcome means the join was rejected →
  `Disconnected { reason }` with the notice text.
- Events via bounded mpsc (256) with **backpressure** (a stalled consumer
  stalls reads); receiver dropped ⇒ reader stops.
- Connect timeout 15 s; read idle timeout 120 s (Twitch pings every
  ~30-60 s). On any failure the last event is `Disconnected { reason }`;
  the caller reconnects. `TwitchChat::close()`/drop aborts the reader.
## Hub (`api::ChatHub`, crates/api/src/chat_hub.rs)

- Lives in **crates/api**, not crates/relay: relay is the SponsorBlock/DeArrow/
  RYD relay set with zero internal-crate dependencies, while the hub must call
  `sources::connect_chat` and speak `model::chat` types, and its consumers are
  the `/x/` routes sitting in `ApiState` — so it lives beside them
  (`ApiState::chat_hub`, `with_chat_hub` for tests).
- One upstream connection per channel: first `subscribe(login)` starts a task
  (`sources::connect_chat`, or an injected `ChatConnector` trait — tests use a
  fake, no network); later viewers share it via a `tokio::sync::broadcast`
  (buffer **512**; a slow viewer lags and skips, never blocks others).
- Limits are named constants (not config keys): **50** channels with a live
  upstream (`CHAT_MAX_CHANNELS`), **200** subscribers per channel
  (`CHAT_MAX_SUBSCRIBERS`) — over either cap the route answers 503 JSON;
  **4** open chat streams per caller, Twitch and YouTube together
  (`client_slots::CHAT_STREAMS_PER_CLIENT`; a signed-in viewer counts as
  the user, a guest as its address, an IPv6 client as its /64) — the
  fifth answers 429 + `Retry-After: 10`, and a closed stream frees its slot;
  idle grace **30 s** after the last viewer leaves before the upstream task
  tears the channel down (a quick reload reuses it); reconnect backoff
  **1 s doubling to 30 s**, reset after a connection that lived ≥ 30 s.
- The hub emits its **own** `Connected` on every successful connect (so a
  joiner's view is deterministic even though `sources` also emits one);
  a silent upstream end becomes `Disconnected { reason: "upstream connection
  ended" }`. A joining viewer first replays the merged latest `RoomState`
  (flags overwrite; `Some(0)` turns a mode off) plus `Connected` while the
  upstream is up — never message history.
- Login validation reuses `api::twitch_hls::normalize_login`
  (lowercase, `^[a-z0-9_]{1,25}$`).

## SSE route (`GET /x/chat/twitch/{login}`, crates/api/src/x_chat.rs)

- `text/event-stream`, one SSE event per `ChatEvent`: `event: chat` +
  `data: <ChatEvent JSON, camelCase>` (externally tagged, so e.g. the
  connected frame is `data: "connected"` and a message is
  `data: {"message":{...}}`). `: ping` comment every 15 s; ends when the
  client disconnects (`Subscription` drops with the stream).
- Headers: `Cache-Control: no-store`, `X-Accel-Buffering: no` (nginx then
  disables buffering by itself). Registered inside `router()` right after
  `/x/live`, so it inherits the per-IP governor rate limit like the other
  `/x/` routes. `/x/`-only: no Piped-compatible path serves it
  (`/chat/...` stays 404).
- Capability: extension name `chat` in the base `/config` list
  (`crates/api/src/extensions.rs`, works without a database).

## UI panel (`crates/web/assets/chat.js` + `chat_section` in twitch.rs)

- The section renders on the live page **and** the offline page (chat works
  without streams); the VOD page has the replay variant instead (see
  VOD chat replay below). Markup carries
  `data-chat-url="/x/chat/twitch/{login}"`, a header (Chat + status span +
  Hide/Show) and an empty `[data-chat-list]`. Beside the player on wide
  screens, below on narrow (`.twitch-live-row` grid at ≥ 900px).
- `chat.js` is a separate asset (`/ui/static/chat.js`, same hash/cache
  pattern) loaded by a `<script>` tag **inside the section**; a global
  `window.rpChatLoaded` guard makes re-evaluation a no-op, and
  document-level `htmx:beforeSwap` (boosted) unmounts / `afterSettle`
  remounts, so exactly one EventSource lives per twitch page.
- Hide-state persists in `localStorage` key `rp:chatHidden` inside
  try/catch (private mode must not throw).
- **Security**: every message/server string lands via `textContent` or
  `setAttribute` only — never `innerHTML`. Display-name color is accepted
  only as `#rrggbb` (dark ones brightened for contrast); anything else
  falls back to the theme color. Emote ids go into the proxy URL only when
  they match `[A-Za-z0-9_-]+`.
- Emotes: ranges are **inclusive code-point indices** → the text is split
  with `Array.from`, so astral code points (emoji) count once. The `<img>`
  src is `proxyBase + /emoticons/v2/{id}/default/dark/1.0?host=static-cdn.jtvnw.net`
  (`jtvnw.net` is already in the proxy allow-list). `proxyBase` comes from
  `data-chat-proxy-base`, which the page always emits (12-19). Signed URLs
  cannot be built client-side, so the proxy serves exactly this emote URL
  shape without a `qhash` (`proxy::upstream_url`, `is_unsigned_twitch_emote`).
- Event handling (camelCase externally-tagged JSON): Connected → status
  "connected"; Disconnected → "disconnected"; EventSource error →
  "reconnecting…" (EventSource reconnects itself). RoomState tags
  (slow/followers/emote-only/subs) show in the header. `/me` messages
  (isAction) render in the user's color with the `.chat-action` class.
  Notices render as `.chat-notice-{kind}` lines. ClearMsg removes by id;
  ClearChat with `login` marks that user's messages `.chat-removed`
  (moderation action, not deletion), without `login` appends
  "Chat was cleared".
- List capped at **200** nodes (oldest pruned). Auto-scroll follows the
  bottom; once scrolled up, new messages raise a "N new messages" button
  instead. Each message node carries `data-msg-id`, `data-user` (lowercase
  login) and `data-badges` (JSON of the badge list — input for the badge
  step).
- Tests: `twitch_tests.rs` (live + offline pages carry the panel with
  `data-chat-url`, VOD page does not, proxy base present only unsigned)
  and the browser smoke check `twitch_chat` in
  `tests/browser/ui_smoke.cjs` (canned SSE via page.route: literal XSS
  text, emote after emoji, notice, clearmsg, clearchat, 200-node cap).

## Tests

- Unit: crates/sources/src/twitch/chat.rs (fixtures: full tags, ACTION +
  emote shift, emoji/code-point ranges, escapes, missing tags, malformed).
- net_ (ignored): crates/sources/tests/net_twitch_chat.rs —
  `net_twitch_chat_join` (connect + Connected on the `001` welcome; Twitch
  is silent about `JOIN` for nonexistent logins, so the join ack is not
  asserted; messages only asserted
  if any arrive, so offline channels pass),
  `net_twitch_chat_rejects_bad_login`.
- Hub unit tests (fake connector): crates/api/src/chat_hub.rs (fan-out order,
  lagging viewer, grace teardown + reload reuse, backoff/reset, failed
  connect, room-state replay, both caps, invalid logins).
- Route tests (no network): crates/server/tests/chat_routes.rs (SSE frame +
  camelCase JSON over the router, 400 bad login, 503 over cap, 404 on the
  Piped paths).

## Chat assets (badges + third-party emotes) — twitch-chat-3

- Route `GET /x/chat/twitch/{login}/assets` (api/src/x_chat.rs) answers
  `{"badges": {"<name>/<version>": proxiedUrl}, "emotes": {"<code>":
  {"url": proxiedUrl, "provider": "bttv|ffz|7tv", "zeroWidth": bool}}}` —
  camelCase, `/x/`-only, never in Piped JSON. All image URLs are proxied
  **server-side** with `proxy::proxied_url` (works even with `hash_secret`
  signing, unlike the client-built emote URLs above). `Cache-Control: no-store`;
  caching lives server-side. Bad login → 400.
- Providers (sources/src/twitch/assets.rs): BTTV
  `api.betterttv.net/3/cached/emotes/global` + `/3/cached/users/twitch/{id}`;
  FFZ `api.frankerfacez.com/v1/set/global` + `/v1/room/{login}`; 7TV
  `7tv.io/v3/emote-sets/global` + `7tv.io/v3/users/twitch/{id}` (the old
  `7tv.app/v3/cosmetics/...` paths were wrong: emotes never loaded). The
  global set's shape was checked against one live answer 12-30:
  `{emotes: [{name, flags, data: {host: {url: "//cdn.7tv.app/emote/<id>",
  files: [{name: "2x.webp", format: "WEBP", ...}]}}}]}`, formats WEBP, AVIF,
  PNG, GIF at 1x-4x; the user document wrapping it as `emote_set` is
  inferred, not yet seen. Channel
  user-ids come from `resolve_logins` (GQL). FFZ `modifier: true` →
  zeroWidth (`sets.<id>.emoticons[]` with `urls`, as of the 2026 API shape;
  legacy `images`/protocol-relative URLs still parse); 7TV entry `flags`
  bit 0 → zeroWidth (seen on the overlay emotes of the global set); BTTV
  never zero-width. Image picks: BTTV "2x", FFZ 2>1>4,
  7TV 2x in WEBP > PNG > GIF (any size of that format next, any CDN file
  last). Provider failures other than 404 are logged
  (`WARN chat assets: <provider> <scope> failed`). Every image URL passes `checked_asset_url`
  (https + exact host allow-list `ASSET_HOSTS`); anything else is dropped.
  A provider failing (or 404 channel, e.g. BTTV for some real logins) only
  omits that provider — the route never fails on it.
- **Badges are always `{}`**: no no-auth public Twitch badge endpoint exists
  (badges.twitch.tv has no DNS record — retired; Helix /chat/badges is 401
  OAuth-only; GQL broadcastBadges carries setIDs but no image URLs; verified
  live 2026-11-28). The whole rendering path (key `<name>/<version>`,
  route shape, chat.js) is implemented and tested with canned data, so
  badges light up the day a source exists.
- Caching (api/src/chat_assets.rs): per-channel assets TTL **600 s**, global
  assets TTL **3600 s**, at most **50** channel entries, at most **5000**
  emote entries per bundle (channel merged first so channel wins; the cap
  trims globals). Fetch is behind a provider trait so route tests inject a
  fake. Cache stores raw URLs; the route proxies per response.
- chat.js rendering: badges from the row's `data-badges` JSON render as
  `img.chat-badge` (alt = badge name) inside `.chat-badges` before the
  name, only when the assets carry that key. Third-party emotes match
  **exact, case-sensitive whitespace tokens** outside native emote ranges;
  a zero-width asset overlays the previous emote via a
  `span.chat-emote-overlay` wrapper. Assets fetch once per panel after the
  stream opens; messages rendered before the assets arrive are rebuilt in
  place. Asset URLs are only loaded when same-origin (they come from our
  own already-proxied route).
- Proxy allow-list (proxy/src/proxy_config.rs): added cdn.betterttv.net,
  cdn.frankerfacez.com, cdn.7tv.app (static-cdn.jtvnw.net was already
  covered by jtvnw.net).

## VOD chat replay — twitch-vod-chat

- Source (sources/src/twitch/vod_chat.rs): `TwitchSource::vod_chat(vod_id,
  offset)` + `vod_chat_cursor(vod_id, cursor)` call the GQL **persisted
  query** `VideoCommentsByOffsetOrCursor` (hash
  `b70a3591ff…adf6a`, variables `{videoID, contentOffsetSeconds, limit}`)
  — the only no-auth VOD-chat path that works: plain `video.comments`
  fields and `chatLogsFrom` are rejected by the endpoint (verified live
  2026-11-28). Twitch's own edge cursors answer `IntegrityCheckFailed`
  from non-browser clients, so **our cursor is `o<seconds>`** (same shape
  as vod.rs). The upstream anchors a ~60-comment window *near* the offset
  and ignores `limit`: pages can start **before** the requested offset and
  overlap neighbours — clients must de-duplicate. `nextCursor`: null iff
  `!hasNextPage`; else `o<max(maxOffset+1, anchor+1)>`; empty page +
  hasNextPage → `o<anchor+600>` (EMPTY_PAGE_JUMP_SECONDS).
- Route `GET /x/chat/twitch/vod/{id}` (api/src/vod_chat.rs): `?offset=<s>`
  (default 0) or `?cursor=<opaque>`, never both (400). Non-digit id → 400;
  offset > 48 h → 400. Answers `{"messages": [{offsetSeconds, camelCase
  ChatMessage…}], "nextCursor": …|null}` `no-store`; `tsMs` is always 0
  (replay places by offset, not wall clock). Errors: GQL NotFound → 404
  "vod not found", other upstream → 502. Page cache: key
  `(vod_id, anchor/60)`, TTL **90 s**, max **200** entries, oldest-evicted
  (bucket hits are usable because of the client-side dedupe).
- Response-shape gotcha (verified live 2026-11-28): an emote fragment may
  have **no `token`** — then the fragment's own `text` is the token, and
  the renderable emote id is `emoteID` (`emote.id` is a compound
  `"34;0;8"` position tag). `GqlVideoCommentEmote` parses both shapes.
- Route seam: `api::VodChatSource` trait (`vod_chat(vod_id, offset) ->
  VodChatFetch`); production `TwitchVodChat(Arc<TwitchSource>)` (TwitchSource
  is deliberately not Clone). `ApiState.vod_chat` + `ApiState.vod_chat_cache`.
- Client (chat.js replay mode): mounts on
  `.twitch-chat[data-chat-replay-url]` (live path unchanged); the `<video>`
  appears in `#player-slot` only after twitch.js runs, so it is polled
  (200 ms). Clock: a 250 ms tick reads `currentTime` — messages with
  `offsetSeconds <= now` render, later ones sit in a pending buffer that
  flushes as the clock advances; ids `offset|login|text` in a Set dedupe
  overlapping pages. Next fetch anchor = server `nextCursor`; chaining
  stays ≤ 600 s ahead of the player and pauses with the video. Seeked:
  back ≥ 10 s behind the last **shown** message clears the list and
  restarts there; ahead of the loaded window re-anchors without clearing;
  small seeks are no-ops. Reuses renderMessage/assets/hide-toggle; unmount
  stops timers and listeners.
- Tests: in-file units in sources (fixture parsing, cursor math, clamp,
  bad ids, stub round-trip); crates/server/tests/chat_vod_routes.rs
  (shape, offset/cursor anchors, 400s, 404/502 mapping, cache hit without
  refetch, Piped paths 404); web units in twitch_tests.rs (VOD page replay
  attrs, no assets url without login, live page has no replay attrs);
  `net_twitch_vod_chat_pages` (reference VOD 2943128086, tolerant of
  deletion); browser check `twitch_vod_chat` (canned page + JSON, scripted
  video clock: buffer ordering, page-overlap dedupe, big seek-back clears
  and refetches).

## Chat sending (twitch-send-1, Nov 2026)
- Backend only (no UI yet): a viewer links their own Twitch account with the
  OAuth **device-code flow** and sends channel chat as themselves via Helix
  `POST /helix/chat/messages`. Scope requested: `user:write:chat` only.
- OAuth/Helix client: `crates/sources/src/twitch/oauth.rs`
  (`TwitchOAuthClient::{start_device, poll_device, refresh, validate, revoke,
  send}`; errors as `TwitchOAuthError`). The application client id is the
  constant `TWITCH_APP_CLIENT_ID` in `crates/sources/src/twitch/gql.rs`
  (public clients are not secret; the app has no client secret).
- Routes (api, `crates/api/src/x_chat_twitch.rs`, all session-only — API keys
  get 401): `POST /x/twitch/link/start`, `GET /x/twitch/link/{linkId}` (the
  poll notices the authorisation and stores the tokens), `GET
  /x/twitch/account`, `DELETE /x/twitch/account`, `POST
  /x/chat/twitch/{login}/send` (body `{"text": "..."}` → 204). Extension name
  `chatSend`, advertised only when a sender is configured.
- Pending links live in memory only (`TwitchLinkStore`, per-user 1, total
  512, TTL min(Twitch, 900 s)); the **device code is server-side only** — the
  page sees just `linkId`. Pacing is enforced by the store (early polls get
  429 + `Retry-After`, `slow_down` widens the interval).
- Send limits: text 1..=500 chars trimmed, control chars rejected except
  newline/tab; per user 20 sends / 30 s (`crates/api/src/send_limit.rs`, 429
  + `Retry-After`). Outcomes map 204 / 409 relink / 403 refused / 429 / 422
  AutoMod-held ("unprocessable", the body carries `dropReason`: Twitch's
  categories) / 404 unknown channel / 502 upstream.
- Tokens at rest: AES-256-GCM envelope `[0x01|nonce|ct|tag]` in
  `twitch_accounts` (`crates/db/src/token_crypto.rs`); key = SHA-256 of
  `"rustpiped:twitch-tokens:v1\n" || token_key`, else the same over
  `hash_secret` with the fallback label, else linking/sending is disabled
  (routes answer 503). See docs/DECISIONS.md.
- Twitch API-shape gotchas (from the stub tests, matching the public docs):
  the token endpoint may send `scope` as a space-separated string **or** an
  array, and `/oauth2/validate` returns `scopes` as an array — the client
  accepts both. Helix send-success is **201 or 202** (202 when AutoMod holds
  the message; `is_sent: false` + `drop_reason.categories` in that case),
  and the message id field is `message_id`, not `id`.

