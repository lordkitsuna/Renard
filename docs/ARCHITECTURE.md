# Architecture

One binary, `renard`, plus PostgreSQL (optional: without it the server runs with no
accounts, feed store or persistent cache). nginx terminates TLS in front of it and talks
to it over TCP or a unix socket.

## Crates (dependency direction: left uses right)
`server` → `web` → `api` → `extractor` → `model`; `api` also uses `db`, `auth`, `proxy`,
`relay`, `sabr` and `sources`; `sabr`, `proxy` and `sources` → `extractor` + `model`.

| Crate | Role |
|---|---|
| `model` | Piped JSON types (serde), no I/O. List fields accept missing/`null`. |
| `extractor` | `Extractor` trait; rustypipe implementation (our fork, pinned in `Cargo.toml`); `RateLimited` and `Cached` decorators (in-memory moka + optional Postgres L2). Also the YouTube helpers around it: the botguard sidecar client, the visitor attestor and the session keeper (one Chromium that keeps saved YouTube sessions renewed). Every decorator method boxes its inner future (debug-build stack depth). |
| `db` | sqlx pool, embedded migrations, runtime queries only (no `query!` macros). `TestDb` gives each test a throwaway schema. |
| `auth` | argon2id password hashing, session tokens, validators. |
| `proxy` | Media/image/manifest proxy under `/proxy` (host allowlist, optional `qhash` signing, Range passthrough, CORS for third-party players). |
| `relay` | SponsorBlock, DeArrow and Return YouTube Dislike relays (cached). |
| `sabr` | YouTube's SABR streaming protocol: UMP framing, the protobuf messages, one session per video that YouTube pushes segments into, and `SabrStream`, which turns that push into random access for a DASH player (`docs/inventory/sabr-wire.md`). |
| `sources` | `Source` trait (service-agnostic items, live status, playback) with `YouTubeSource` (over a shared `Extractor`) and `TwitchSource` (Twitch's public web GQL: channels, live status, past broadcasts, playback, chat); YouTube live chat and replay. Shared types in `model::source`. |
| `api` | axum handlers: the Piped-compatible API, `/x/*` extensions (feed, DASH/HLS, the Android app's `/x/app/v1/*`, API keys), LibreTube sync (`/meta`, `/v1/*`), signed-in playback (`viewer_streams`: a viewer's kept session first), the SABR segment routes, and the cookie-session/feed/history logic used by the web UI. |
| `web` | maud pages under `/ui`, YouTube-style URL redirects, embedded static assets (htmx, Shaka, player JS, CSS). Talks to the database only through `api`. |
| `server` | Config (`--config` TOML, no env overrides), CLI (`create-user`), wiring, background tasks, tokio runtime (8 MiB worker stacks). |

## Request flow
- `/` → `/ui/`. `/ui/*` → web pages (security headers, CSRF, Origin check).
- Piped routes (`/streams/{id}`, `/search`, `/channel/{id}`, `/feed`, …) → api handlers →
  `Cached(RateLimited(RustyPipe))` → YouTube. Media URLs in responses point at `/proxy`.
- `/proxy/*` → upstream media hosts (allowlisted); bytes stream through the server.
- `/x/dash/{id}.mpd` → DASH manifest: from a SABR stream when one serves the video (segment
  URLs under `/proxy/sabr/...`, served from that stream), otherwise built from the adaptive
  streams' plain links (proxy URLs only).
- Who is asking decides how a video is fetched: a viewer (web session, login token or API
  key) whose YouTube session the keeper holds gets the signed-in fetch first; everyone
  else gets the guest fetch, with a signed-in retry after a bot wall when they saved
  cookies.

## Background tasks (only with a database)
- Feed refresher: every 60 s claims due channels; per channel the RSS feed is a change
  detector and the extractor's channel page is fetched only for new video ids; items are
  stored as JSON rows. Maintenance every 10th tick. Authenticated `/feed` serves stored
  items for recently refreshed channels and fetches the rest live.
- Cache sweep (persistent metadata cache, 7-day retention).
- Flag check (optional `[feed] check_new_items`): members-only and age-restricted flags of
  new feed items.
- Twitch live poller: every 120 s, live status of followed Twitch channels, plus past
  broadcasts.
- Session keeper (`[youtube.keeper]`): one Chromium holding each saved YouTube session,
  re-storing its renewed cookies every 3 minutes.

## Background tasks (without a database too)
- SABR stream sweep: drops streams idle for 120 s.
- Inbound-limiter eviction.
- Visitor attestor (`[youtube.attestor]`): every 15 minutes while a guest used SABR in the
  last hour, one short watch page in Chromium for a trusted guest visitor.

## Web UI
- Server-rendered with htmx boosted navigation. `ui.js` loads the player scripts in order
  (Shaka, player, SponsorBlock, mini-player, history) on watch pages and moves a playing
  video into the mini-player across navigations.
- Browser smoke test: `tests/browser/ui_smoke.cjs` (Playwright, headless Chromium), run by
  the ignored Rust test `net_browser_ui_smoke`.

## Sources layer
`sources` is the layer where YouTube and Twitch share one shape: the `Source` trait
(extracting `Item`s, live status, playback). `YouTubeSource` wraps a shared `Extractor`
(no new fetch logic); `TwitchSource` speaks Twitch's public web GQL. Shared types
(`Service`, `Item`, `ItemKind`, `ChannelRef`, `LiveStatus`, `Playback`) live in
`model::source`. The Twitch routes, the Twitch live poller and live chat use it.

## Android app
`android/` is the first-party app (`docs/android/`). It talks to the server only over the
HTTP API (`docs/openapi.json`); no Cargo member, build script or include points into it.
