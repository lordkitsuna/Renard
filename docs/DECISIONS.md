# Decisions

Owner decisions that are still in force. When a decision changes, edit it here (and say
when); the old text goes to `HISTORY.md`. Dates are 2026.

## Goal and scope
- Purpose: easy viewing of YouTube and Twitch, and tracking of new releases and live
  streams, for a small household. Self-hosted, single binary, PostgreSQL as the only
  external service.
- Two front doors: our own server-rendered web UI, and a Piped-compatible JSON API for
  LibreTube (and older Piped clients).
- Compatibility means the HTTP API only: Piped's JSON shapes, routes and proxy URL form.
  No import of any Piped database (6.1 dropped, 11-15); Piped internals are a reference,
  not a spec.
- nginx always sits in front (11-17): TLS, HTTP/2, caching and any CORS for third-party
  frontends are nginx's job. The app never does TLS. Prefer a unix socket between nginx
  and the app where it adds value.

## API
- Never change or remove an existing Piped field, its type or meaning; only add.
- New routes live under `/x/`. `/config` lists our capability groups in `extensions`
  (single source of truth: `crates/api/src/extensions.rs`; table in `docs/inventory/api.md`).
- Upstream behaviour wins where it is known (e.g. `/c/{name}` returns JSON, `OPTIONS`
  answers 200 with no CORS headers, `/trending` returns `[]` since YouTube removed it).
- Not built, by decision: `/version`, `/webhooks/pubsub` (we poll RSS), `/storage/*`.

## Accounts and data
- Accounts are optional (`[db] database_url` unset = no accounts). Registration is a
  config flag, default off; the first account is made with `renard create-user`.
- Sessions: random opaque tokens, stored as sha256 hashes, with expiry; no JWT.
  Passwords: argon2id (default parameters), hashed off the async runtime.
- Web UI login: HttpOnly SameSite=Lax cookie on `/ui`, CSRF token, Origin check.
- Watch history only for logged-in users, on by default, per-user switch.
- Per-playlist "don't remember positions" (logged-in users; stored in `playlist_prefs`).
- Every per-user content table has a `service` column (`youtube`; `twitch` later).

## YouTube
- Extraction through our fork of rustypipe behind our `Extractor` trait
  (its `RENARD-CHANGES.md` lists the changes). No PO tokens / botguard in use (iOS/TV clients).
- Botguard (2026-12-02, owner-approved; supersedes "no botguard in use" above as far
  as SABR goes): the external `rustypipe-botguard` sidecar, enabled ONLY by an
  explicit `[youtube.botguard] bin` path — never auto-detected (we always pass
  `no_botguard()` unless configured). PO tokens flow only into SABR requests
  (streamerContext f2 + `pot=` on init fallbacks), never into `/streams` JSON,
  caches, logs or Debug output (`PoToken` newtype, `serde(skip)`, redacted Debug).
  SABR player client is configurable (`[proxy.sabr] player_client`, `mweb` default /
  `desktop`); the session identity follows the client that produced the player
  response. A missing or broken sidecar degrades to today's no-token IOS path with
  one warning; hard per-call timeout. Live validation of the tokens is yt-sabr-4b.
  With botguard on, plain `/streams` stays on rustypipe's botguard-off client order
  `[Ios, Tv]` (yt-sabr-4b): only the SABR player response uses the web client.
- Player-JS solver (2026-12-06, owner-approved): web-family clients need YouTube's
  `n`/`sig` challenges solved. We vendor yt-dlp's maintained solver bundle
  (`vendor/yt-dlp-ejs/` in the rustypipe fork, Unlicense + bundled ISC/MIT, pinned with sha256) and run
  it in the QuickJS engine rustypipe already links (rquickjs upgraded 0.9 → 0.15
  for speed); no external JS runtime, no new crate. Updating = replacing the two
  bundle files from a newer yt-dlp-ejs release (see its README).
- SABR session follows the player (yt-sabr-4d, 2026-12-06): the format a player
  fetches (init or segment) is pinned as the session's active track and the only
  preferred format; before any pin the session adopts YouTube's own cold-start
  format. Field 2 lists only formats whose init we hold. Server SABR contexts
  (parts 57/59) are stored and echoed per the reference client. These match
  googlevideo's client behaviour and are what made both web clients play.
- Signed-in fetches (yt-auth-1, 2026-12-06): a user's YouTube cookie travels per call
  (`Extractor::streams_with_credentials`, `model::credentials::Credentials`), never
  reads or writes any cache shared between users, stays rate limited, and a rejected
  cookie (`CredentialsRejected`) never trips the shared circuit breaker. The trait
  default refuses rather than fetching anonymously.
- YouTube cookie storage (yt-auth-2, schema owner-approved 2026-12-06): table
  `youtube_accounts`, one encrypted cookie per user (AES-256-GCM envelope bound to the
  user id), plus the latest "Test my cookies" result.
- Signed-in playback retry (yt-auth-4, owner 2026-12-06: web UI only): `/x/dash` retries
  a guest-walled video once as the viewer when they have stored cookies, served through
  their own SABR stream; Piped `/streams` stays anonymous (a SABR-only signed-in answer
  has no URLs a LibreTube client could use). SABR streams of web-UI viewers are keyed
  by user id (session cookie), not by address bucket.
- Politeness: Cached(RateLimited(RustyPipe)); one stable client identity; outbound rate
  limit + circuit breaker with stale-if-error; persistent cache in Postgres.
- Guest-only cutoff (fix-guest-cutoff, owner 2026-12-26): YouTube's refusal of this
  server's guests ("confirm you're not a bot", captcha, try later) opens the breaker for
  guest fetches only, with its own backoff; signed-in fetches pass it, and a guest
  request refused by it still gets the viewer's signed-in retry. HTTP 429, botguard
  failures and login requirements still stop every fetch. A cached streams answer is
  served only while its media links live (`expire=`, 10 min margin).
- Account pause (fix-account-pause, 2026-12-27, after the owner's account was refused):
  when YouTube answers one account's signed-in fetches with a bare "Video unavailable"
  on two different videos within 10 minutes, that account makes no signed-in request
  for 10 minutes and its viewer is served as a guest; a signed-in success clears the
  count. A failed kept fetch is not repeated with the stored cookies of the same
  account, and the player does not auto-retry a lasting refusal.
- Network tests (owner 2026-12-27): tests that talk to YouTube share the server's
  address and account, so `net_*` tests and the browser smoke run once per batch before
  a deploy, only when YouTube-facing code changed, with at most one rerun.
- Subscription feed: channel RSS as change detector, channel page fetched only when RSS
  shows a new video; background refresher.
- SABR (11-13, option A): a canary live test watches for plain adaptive streams
  disappearing; server-side SABR + PO tokens only when it fires. Google BotGuard never
  runs in viewers' browsers.

## Web UI and player
- Server-rendered HTML (axum + maud + htmx); a small JS island for the player and a
  persistent mini-player. Dark-first, Piped-like, small-screen friendly.
- Player: Shaka + server-generated DASH manifest (`/x/dash/{id}.mpd`), native `<video>`
  fallback. Live items pinned first; one source-agnostic item card (video | live | vod).
- Every JavaScript change must pass the headless browser smoke test.
- `web::pages` is `pub(crate)`; `web::router` is `pub` (the only web entry point for
  router-level tests).
- maud: inside `html!`, `let` is parsed as a pattern, not a statement binding — keep
  bindings outside the macro.

## Testing
- Network tests can flake: YouTube "not a bot" confirmation pages fail sometimes. List the
  failing tests in the report; never touch or loosen them.
- Browser smoke: `net_browser_ui_smoke` (server/tests/browser_smoke.rs) is NOT `#[ignore]`d —
  it runs in the regular suite; run it without `--ignored`.
- Web tests: unit ones `use crate::testutil::*`; router tests live in `crates/server/tests/`
  via `server::web::router(...)`.

## Repo hygiene
- The untracked `data/` directory is live instance data — never touch or stage it.

## Roadmap decisions (11-17)
- Phase 7 = Twitch track first, with read-only YouTube live chat built on the same chat
  relay; then audio download and transcripts.
- Dropped: local recommendations, PWA, native TLS/HTTP/2/HTTP/3, and Piped's own extra
  features (LBRY, captcha, Matrix federation, geo restriction, S3, PubSub).
- After Phase 6 (deferred): player extras (storyboards, loudness, auto-translated subtitles,
  audio-only, PiP, sleep timer), clickable timestamps, feed paging/filters + `/x/streams?ids=`
  (with the LibreTube fork work), admin metrics.

## Sources layer (11-19, owner-approved design)
- A `Source` trait, one implementation per service: `resolve_channel` (URL/handle/login →
  stable channel ref), `channel_items` (uploads/VODs/clips as common `Item`s),
  `live_status` (batched), `playback` (proxied manifest URL + live flag), later `chat`.
  The YouTube source wraps the existing `Extractor` with no behaviour change.
- `Item` = service, id, kind (video | live | vod | clip), title, channel, thumbnail,
  published, duration, live_since, viewers. One combined feed: live pinned first with a
  LIVE badge, the rest by date.
- Twitch is web UI + `/x/` only; it never appears in the Piped-compatible JSON
  (LibreTube cannot play it).
- Twitch video goes through our proxy by default (privacy, works everywhere); a config switch
  lets the browser fetch Twitch's video hosts directly to save server bandwidth.
- Twitch follows: import by pasting a list of channel names, and by signing in with Twitch
  (OAuth device-code flow, admin-registered client id, read-only follows scope); the same
  sign-in is reused for chat sending.
- YouTube live status: shown only when already visible in data we fetch anyway; no extra
  per-channel live-tab polling for now (revisit later).
- URLs: `/ui/tw/{login}` (live channel), `/ui/tw/v/{id}` (VOD), `/ui/tw/clip/{slug}`. No
  root-level Twitch-style redirects (they would clash with our routes).
- Build order, one step each: (1) Source trait + YouTube implementation, no behaviour change;
  (2) Twitch follows (paste list + sign-in import) and live status in the feed; (3) Twitch
  live playback; (4) VODs and clips; (5) chat incl. read-only YouTube live chat.

## jellyfin-rs backend extensions (owner 11-20)
Renard is the only backend of jellyfin-rs's "remote channels" library (another owner
project). All additions are under `/x/`; the Piped API stays untouched. Order (interleaved
with Phase 7): sources-2a → **x-hls** → sources-2b (+ `/x/feed`, `/x/subscriptions`) →
**api-keys** → Twitch live playback → Twitch VODs.
- `GET /x/hls/{id}.m3u8`: master playlist of our own variant playlists
  (`/x/hls/{id}/{itag}.m3u8`, fMP4 byte ranges, H.264 + AAC only, separate AAC
  `EXT-X-MEDIA` group); `BANDWIDTH`, `RESOLUTION`, `CODECS`, `FRAME-RATE` per variant;
  `?maxHeight=N`; for a live item the same URL returns the proxied live HLS. Contract: a fresh
  master is valid ≥ 2 h (stream cache ≤ 4 h, media URLs ~6 h); longer sessions refetch.
- `GET /x/feed?since=<epoch_ms>&cursor=&channels=service:id,...`: YouTube + Twitch, ordered
  by DISCOVERY time (when our refresher first stored the item; new column, set once), opaque
  cursor (discoveredAt, service, id), stable, no gaps/duplicates. Items: `service`, `id`,
  `channelId`, `kind` (video|live|upcoming|vod), `scheduledStartMs`, `membersOnly`,
  `ageRestricted` (null = not yet known), plus StreamItem fields incl. `uploaded`.
- `GET /x/streams/{service}/{id}`: detail view with the same flags.
- `GET /x/subscriptions`: `service`, `id`, `name`, `avatar`, `available`, `banner`,
  `description` (when stored).
- API keys: per user, created/revoked in the web UI (Settings → API keys), stored hashed,
  shown once, long-lived; sent as `Authorization: Key <key>` (plain Piped tokens unchanged);
  requests with a key get a per-key rate-limit bucket instead of the per-address one.
  A key is its user (owner, 12-28: "the API key is meant to be a per user secret so it
  should be treated as being that user"): it plays through the user's YouTube login and
  kept session, owns their SABR streams and sends their watch reports. Managing cookies,
  keys, sessions and chat stays session-only.
- Twitch: `thumbnailTemplate` (proxied, `{width}x{height}`) plus `thumbnail` at 640x360; VOD
  `expiresAt` (created + channel retention) and muted segments if the same GQL call has them.
- 12-10 design (`docs/design-library-extensions.md`): `thumbnailTemplate` is replaced by
  fixed signed sizes (`thumbnails`), because `qhash` signs the path; Twitch items become
  `vod`/`ended` after the broadcast; flags `null` = not yet known.
- Not doing for them: retention config key, YouTube thumbnail size arrays, clips, push.

## Media-server answers (12-11, jellyfin-rs via the owner)
- Past Twitch broadcasts: on a channel's first sync the media server pages
  `/x/channels/twitch/{login}/videos` back to its first-sync window; no deeper
  backfill. The list now carries proxied `thumbnails` and `expiresAt` (its raw
  `thumbnail` template stays for compatibility).
- Watch positions: synced to `POST /x/history` and kept on their side too;
  `GET /x/history/{videoId}` added for the read on open.
- Polling (`/x/feed` 10-15 min, `/x/live` 2 min) is fine; no push. If ever, a
  long-poll on `/x/live` is the useful one.
- Members-only hidden by default; age-restricted shown with an adult rating
  (they play nowhere through Renard: `reason: age_restricted`). `null` is
  treated as "probably fine", so `[feed] check_new_items` stays off by default.
- OpenAPI: `docs/openapi.json`, served at `GET /x/openapi.json`; they check
  their client models against it in a test, so keep it in step with the routes
  (`server/tests/openapi_routes.rs` checks every documented path is routed).

## Web UI images through the proxy (owner 12-14)
- Every thumbnail, avatar and banner on the web UI loads through the
  instance's image proxy (`/proxy/...`, Twitch via `/proxy/twitch/...`), so
  the browser never contacts YouTube or Twitch for images. The CSP is
  `img-src 'self' data:`.
- The proxy keeps popular images in memory (`[proxy] image_cache_mb`, default
  64, 0 = off): admitted on the second request within an hour, at most an
  hour (less if upstream says so), only `200 image/*` of known size up to
  2 MB, least recently used evicted. Ranged Twitch media requests bypass it.
  It works without nginx's cache and also covers `/proxy/twitch/` images.

## Twitch (Phase 7)
- Own Twitch source: public web GQL (the web client's public client id, as streamlink does;
  no account needed to watch) → playback token → HLS, played by Shaka; proxy hosts
  `ttvnw.net`, `jtvnw.net`. Channels stored by Twitch numeric user id; login kept for display.
- Live status: one batched GQL query per 100 followed channels, every 2 minutes, only for
  channels someone follows.
- Chat relay: anonymous read-only; sending via OAuth device-code flow (admin registers a
  client id; chat scopes only); emotes, badges, sub/raid notices, BTTV/FFZ/7TV.
- Optional ad-free viewing via a separately pasted Twitch session token, stored encrypted
  per user, with a clear warning; playback tokens cached per user. No ad filtering.
- Clips, VODs with chat replay, low-latency toggle, theater mode. Mod actions maybe later.
- Feed and search (owner 12-25): both show YouTube and Twitch together by default, with
  All / YouTube / Twitch buttons. The feed gets each followed channel's saved broadcasts
  in the background (one VOD list request per channel about every 30 minutes), not only
  the streams the poller saw live. Search with All puts a row of Twitch live streams and
  channels above the YouTube results.

- Twitch chat badges (twitch-chat-3, verified live 2026-11-28): NO public no-auth badge
  endpoint exists (badges.twitch.tv has no DNS record — retired; Helix /chat/badges is
  401 OAuth-only; GQL broadcastBadges gives setIDs but no image URLs). `badges` in
  `/x/chat/twitch/{login}/assets` is always `{}`; the rendering path is fully plumbed
  and lights up if a source ever appears. BTTV quirks: `/3/cached/emotes/global`
  works but `/3/cached/global` is 404; the user endpoint 404s for some real logins
  (pajlada) — treat NotFound as "channel has none", not an error.
## First-party Android app (owner 12-25)
- Renard gets its own Android app (Kotlin) that offers what the web UI does,
  made for phones. It replaces work for legacy clients: LibreTube and old
  Piped clients keep the Piped-compatible API as it is, but get no new
  features. App features go into the extended API (`/x/...`), never into
  Piped-shaped responses.
- Renard stays the only backend: the app talks only to the Renard server the
  user enters, never to YouTube, Twitch or googlevideo.
- The app lives in `android/` in this repository and must never be required
  to develop, build, test or deploy Renard: no Cargo member, `build.rs`, path
  dependency or `include_str!` points into it, and everything works with it
  deleted and without a JDK or Android SDK. The app reads the server's
  contract (`/x/openapi.json`); the server never reads app files. App checks
  are separate and opt-in.
- No Google services (no Firebase). The release signing key is the owner's.
- Chosen in android-1 (12-25), open to the owner's change until the first
  release: application ID `app.renard` (fixed once released), `https` only,
  dependencies wired by hand, API models by hand with a contract test.
- Plan and audit: `docs/android/`.

## LibreTube fork (replaced 12-25 by "First-party Android app")
- Revert e7812c76b and abd907390, resolve the three conflicts, Piped vs NewPipe as a
  setting, keep the `/proxy` path prefix, remove the Trending tab, later use the extended API.

## Twitch chat sending (twitch-send-1, Nov 2026)
- Device-code flow, public client, no client secret (a native-app style
  client): the client id is a constant in the binary (`TWITCH_APP_CLIENT_ID`
  in sources `twitch/gql.rs`); it is not a secret and must never be treated
  as one, but do not echo it in logs or docs. Only `user:write:chat` is
  requested. Helix `POST /chat/channels` sends; the device code stays
  server-side (the page polls our own link id instead).
- Token encryption key (owner decision for this step): new optional config
  `[twitch] token_key` (≥ 32 chars). Sub-key = SHA-256("renard:twitch-
  tokens:v1\n" || token_key); with no token_key but a `[proxy] hash_secret`,
  the fallback uses the label "rustpiped:twitch-tokens-from-hash-secret:v1"
  (weaker: the same secret as the proxy hashes); with neither, linking and
  sending are disabled (routes 503, `chatSend` not advertised). Rotating the
  key invalidates all links (users re-link; rows fail decryption and are
  reported as relink).
- Pending device links are in-memory only (max 1/user, 512 total, 900 s
  cap): a restart simply costs the in-flight sign-ins; no table was worth it.
- All chat-send routes are session-only: an API key is 401 (chat posting
  must follow a logged-in viewer), no database is 404 NOT_ENABLED.

## Proxy secret and access logs (owner 12-19)
- `[proxy] hash_secret` is required: `ServerConfig::load` (startup, CLI
  subcommands, `check-config`) refuses a missing or blank value, so the
  media/image proxy never serves unsigned URLs.
- `?authToken=` in query strings stays accepted (Piped clients need it on
  `/feed`, `/feed/rss`; also `/x/feed`, `/x/feed/items`, `/x/live`). Keeping
  it out of nginx access logs is the operator's job; `docs/INSTALL.md`
  documents a `$uri` log format.
- `qhash` is 128 bits: the first 32 hex characters of BLAKE3 (raised from
  Piped's 8 hex characters, 32 bits, in audit-1 `53ab68c`).
- One unsigned exception: Twitch's own chat emotes, which the browser builds
  itself (`static-cdn.jtvnw.net/emoticons/v2/{plain id}/default/dark/1.0`, no
  other query pairs; `proxy::upstream_url`). Everything else needs `qhash`.

## Signed-in SABR first (owner 12-24)
- Renard is a personal player for the household, not an anonymising proxy
  like Piped: "I don't care if YouTube sees what I watch, I just don't like
  their player." Playback may go through a signed-in account for every
  video, and the account's watch history may fill.
- Long term the requests should look as much like the real browser's as
  possible, even where not needed today (PLAN.md "Now", sabr-web-*).
- Audio only (owner 12-25): the player drops the video track
  (fix-audio-only-video), so the client receives no video. The server's
  SABR session keeps asking YouTube for audio and video, as the web
  player does; no audio-only SABR session.
- Playback reports (owner 12-27, yt-watch-reports): "I don't care if they
  know what I watch." A viewer who watches signed in has their player's
  play, pause, seek and end turned into the playback reports YouTube's own
  page sends (`/api/stats/playback`, `/api/stats/watchtime`), as their
  account, so the account looks like a person watching and the account's
  history fills. Only those two: the page's quality reports, event logs
  and `ptracking` stay unsent (the owner's own browser blocks them and
  plays fine). Guests send nothing.
  A playlist's "remember" setting does not stop them (owner 12-27: "No
  that could anger YouTube"): it only keeps Renard from saving resume
  positions, so a music playlist starts every song from the beginning.
- Fetch like the page (owner 12-27, after the throwaway account was refused
  while real Chrome played on the same address): first the signed-in
  fetch uses the page's own `get_watch` request (yt-get-watch); once that
  is live, the session keeper's real Chromium fetches for Renard (the
  page's request, PO token and attestation), with the emulation kept as
  the other path.
- YouTube's hold before a video (owner 12-27, via the fork session):
  desktop web stays for signed-in viewers, as close to the browser as
  possible (MWEB is off the table). The player shows a countdown while
  YouTube holds the video, naming an ad break only when one is
  scheduled. Never tell YouTube an ad was shown when it was not.
- Recommended for every install (owner 12-29): "it should be highly
  recommended to use the all signed in path to avoid bot blocks". The
  README, `docs/INSTALL.md` and the wiki present botguard, the session
  keeper and each person's saved YouTube cookies as the recommended setup,
  not as advanced extras; guest playback stays the fallback.
- Fork rustypipe (owner 12-27, done 12-27): Renard's patches live in our own
  fork, <https://github.com/lordkitsuna/rustypipe>, where its tests run and
  new work happens. Renard depends on it by git URL, pinned to a commit.
  GPL-3.0 notices kept. New dependencies are asked for first, there too.

## Name and look (owner 12-19)
- The project is **Renard** (was rustpiped). Program, packages, paths and the
  service user are `renard`; prose says Renard.
- Labels that derive keys or tokens keep `rustpiped` (`db::token_crypto`
  domains, the CSRF label): renaming them would void stored secrets.
- The web UI follows the Foxden family's Ember theme ("not a perfect match,
  same colours and styles"): warm near-black surfaces, cream text, fox orange
  `#f2762e` → amber `#f6a33b`, always dark text on orange, Inter at 15px, 8px
  controls / 10px cards, amber 2px focus. Ember is dark only; Renard keeps
  its light theme preference with a warm light variant (orange text there is
  `#a94a0e` for contrast).
- The mark follows the family's construction (gradient shape, cream accent,
  dark marks on a dark rounded square): a fox head in profile that reads as
  a play button.

