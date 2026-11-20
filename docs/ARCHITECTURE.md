# Architecture

One binary, `rustpiped`, plus PostgreSQL (optional: without it the server runs with no
accounts, feed store or persistent cache). nginx terminates TLS in front of it and talks
to it over TCP or a unix socket.

## Crates (dependency direction: left uses right)
`server` → `web` → `api` → `extractor` → `model`; `api` also uses `db`, `auth`, `proxy`,
`relay`; `sources` → `extractor` + `model` (nothing calls it yet).

| Crate | Role |
|---|---|
| `model` | Piped JSON types (serde), no I/O. List fields accept missing/`null`. |
| `extractor` | `Extractor` trait; rustypipe implementation; `RateLimited` and `Cached` decorators (in-memory moka + optional Postgres L2). Every decorator method boxes its inner future (debug-build stack depth). |
| `db` | sqlx pool, embedded migrations, runtime queries only (no `query!` macros). `TestDb` gives each test a throwaway schema. |
| `auth` | argon2id password hashing, session tokens, validators. |
| `proxy` | Media/image/manifest proxy under `/proxy` (host allowlist, optional `qhash` signing, Range passthrough, CORS for third-party players). |
| `relay` | SponsorBlock, DeArrow and Return YouTube Dislike relays (cached). |
| `sources` | `Source` trait (service-agnostic items, live status, playback); `YouTubeSource` wrapping a shared `Extractor` and `TwitchSource` over the public web GQL `users` query (resolve + batched live status; items/playback not yet); shared types in `model::source`. Unused yet. |
| `api` | axum handlers: the Piped-compatible API, `/x/*` extensions, LibreTube sync (`/meta`, `/v1/*`), and the cookie-session/feed/history logic used by the web UI. |
| `web` | maud pages under `/ui`, YouTube-style URL redirects, embedded static assets (htmx, Shaka, player JS, CSS). Talks to the database only through `api`. |
| `server` | Config (`--config` TOML, no env overrides), CLI (`create-user`), wiring, background tasks, tokio runtime (8 MiB worker stacks). |

## Request flow
- `/` → `/ui/`. `/ui/*` → web pages (security headers, CSRF, Origin check).
- Piped routes (`/streams/{id}`, `/search`, `/channel/{id}`, `/feed`, …) → api handlers →
  `Cached(RateLimited(RustyPipe))` → YouTube. Media URLs in responses point at `/proxy`.
- `/proxy/*` → upstream media hosts (allowlisted); bytes stream through the server.
- `/x/dash/{id}.mpd` → DASH manifest built from the adaptive streams (proxy URLs only).

## Background tasks (only with a database)
- Feed refresher: every 60 s claims due channels; per channel the RSS feed is a change
  detector and the extractor's channel page is fetched only for new video ids; items are
  stored as JSON rows. Maintenance every 10th tick. Authenticated `/feed` serves stored
  items for recently refreshed channels and fetches the rest live.
- Cache sweep (persistent metadata cache, 7-day retention) and inbound-limiter eviction.

## Web UI
- Server-rendered with htmx boosted navigation. `ui.js` loads the player scripts in order
  (Shaka, player, SponsorBlock, mini-player, history) on watch pages and moves a playing
  video into the mini-player across navigations.
- Browser smoke test: `tests/browser/ui_smoke.cjs` (Playwright, headless Chromium), run by
  the ignored Rust test `net_browser_ui_smoke`.

## Sources layer (built, unused yet)
`sources` is the layer where YouTube and Twitch share one shape: the `Source` trait
(extracting `Item`s, live status, playback) and `YouTubeSource`, which wraps a shared
`Extractor` (no new fetch logic). Shared types (`Service`, `Item`, `ItemKind`,
`ChannelRef`, `LiveStatus`, `Playback`) live in `model::source` so later consumers (feed
store, Twitch source) can name them. Live status is derived from the channel's first page
of items (no extra fetches); playback reuses the watch page's DASH path for VODs and the
extractor's HLS manifest URL for live. Twitch (chat, uploads) comes before anything calls
this crate.
