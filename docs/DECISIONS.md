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
  config flag, default off; the first account is made with `rustpiped create-user`.
- Sessions: random opaque tokens, stored as sha256 hashes, with expiry; no JWT.
  Passwords: argon2id (default parameters), hashed off the async runtime.
- Web UI login: HttpOnly SameSite=Lax cookie on `/ui`, CSRF token, Origin check.
- Watch history only for logged-in users, on by default, per-user switch.
- Per-playlist "don't remember positions" (logged-in users; stored in `playlist_prefs`).
- Every per-user content table has a `service` column (`youtube`; `twitch` later).

## YouTube
- Extraction through the vendored, patched rustypipe behind our `Extractor` trait
  (`vendor/rustypipe/PATCHES.md`). No PO tokens / botguard in use (iOS/TV clients).
- Politeness: Cached(RateLimited(RustyPipe)); one stable client identity; outbound rate
  limit + circuit breaker with stale-if-error; persistent cache in Postgres.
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

## Roadmap decisions (11-17)
- Phase 7 = Twitch track first, with read-only YouTube live chat built on the same chat
  relay; then audio download and transcripts.
- Dropped: local recommendations, PWA, native TLS/HTTP/2/HTTP/3, and Piped's own extra
  features (LBRY, captcha, Matrix federation, geo restriction, S3, PubSub).
- After Phase 6 (deferred): player extras (storyboards, loudness, auto-translated subtitles,
  audio-only, PiP, sleep timer), clickable timestamps, feed paging/filters + `/x/streams?ids=`
  (with the LibreTube fork work), admin metrics.

## Twitch (Phase 7)
- Own Twitch source (GQL playback token → HLS) behind a source abstraction shared with
  YouTube (designed with the owner before coding); proxy hosts `ttvnw.net`, `jtvnw.net`.
- Live status in one combined subscription feed, live pinned first.
- Chat relay: anonymous read-only; sending via OAuth device-code flow (admin registers a
  client id; chat scopes only); emotes, badges, sub/raid notices, BTTV/FFZ/7TV.
- Optional ad-free viewing via a separately pasted Twitch session token, stored encrypted
  per user, with a clear warning; playback tokens cached per user. No ad filtering.
- Clips, VODs with chat replay, low-latency toggle, theater mode. Mod actions maybe later.

## LibreTube fork (separate project, after the rewrite)
- Revert e7812c76b and abd907390, resolve the three conflicts, Piped vs NewPipe as a
  setting, keep the `/proxy` path prefix, remove the Trending tab, later use the extended API.
