# Starter prompt: Renard for Android (first-party app)

Paste everything below the line into a new session in the Renard repo.

---

## Goal

Plan, then start building, **Renard for Android**: a first-party Kotlin app
that offers everything Renard's web UI does, made for phones. Renard (this
Rust server) stays the only backend. The app never talks to YouTube or
Twitch directly: every request goes through Renard. That keeps one identity
toward YouTube (the session keeper's browser, sabr-web-6) and keeps
signed-in playback working.

The owner decided (12-25) that a first-party app replaces work for legacy
clients: LibreTube and old Piped clients keep the Piped-compatible API as
it is, but get no new features. Add this decision to `docs/DECISIONS.md`
in the first session, under a new heading "First-party Android app
(owner 12-25)". It supersedes the "LibreTube fork" section; mark that
section as replaced, don't delete it.

## Read first

1. `AGENTS.md` (all rules apply), `PLAN.md`, `docs/dev-environment.md`.
2. `docs/DECISIONS.md`: the sections "API", "Accounts and data", "YouTube",
   "Web UI and player", "Twitch (Phase 7)" and "Signed-in SABR first".
3. Use helpers for the bulk reading:
   - `crates/api/src/config.rs`: the route table.
   - `/x/openapi.json` (`crates/api/src/openapi.rs`): the extended API's
     schema.
   - `crates/web/src/`: every feature the app must match.
   - `crates/web/assets/app.css` and `crates/web/src/brand.rs`: colours,
     type and the mark.

## What the app must do (parity with the web UI)

Check this list against `crates/web/src` before planning. It is a starting
inventory, not a contract.

- **Account:**
  - Sign in to a Renard server (server URL plus a Renard account).
  - Save YouTube cookies for signed-in playback (`/x/youtube/cookies*`),
    and show whether the keeper holds the session.
  - Link a Twitch account (`/x/twitch/link/*`).
  - API keys and settings (`/x/preferences`).
  - Admin overview, for admins only.
- **Feed:**
  - Subscriptions feed with groups and filters (`sub_groups`,
    `feed_filter`), live items pinned first, one source-agnostic card
    (YouTube video, YouTube live, Twitch live, Twitch VOD).
  - "Load more" pagination.
- **Browse:** search with suggestions, channel pages with tabs, playlists,
  trending (only if the web UI still has it).
- **Watch:**
  - YouTube playback through Renard's DASH manifest (`/x/dash/{id}.mpd`,
    signed-in SABR through `/proxy/sabr/...`).
  - Quality and speed controls, SponsorBlock segments with auto-skip,
    DeArrow titles and thumbnails, chapters.
  - Description with links and timestamps, comments with replies,
    transcript.
  - Up next and autoplay (`watch_next`), a queue built from a playlist
    (`playlist_queue`), resume position.
- **Live:** YouTube live chat and replay (`/x/chat/youtube/*`), Twitch
  live and VODs over HLS, Twitch chat (read over SSE, and send when linked).
- **Library:**
  - History with resume positions (pause, remove, clear).
  - Your own playlists: create, rename, add, remove, reorder if supported.
  - Playlist preferences.
  - Subscription import and export (YouTube and Twitch).
- **Downloads:** audio download (`/x/download/{id}/audio`); video
  downloads if the API is extended (see A5).
- **Phone-only features** the web UI can't offer:
  - Background playback with a media notification (Media3
    `MediaSessionService`), picture-in-picture, lock-screen controls.
  - Opening shared YouTube/Twitch links in the app: intent filters
    matching the URL forms in `crates/web/src/youtube_urls.rs`.
  - New-upload and go-live notifications.
  - Offline downloads, and a cache so the feed and library open
    instantly.

## App architecture (recommendations; record what you choose)

- **Placement:** a new `android/` directory in this repo, so the API and
  the app change in the same commit. It is a Gradle project, outside the
  Cargo workspace. Add `.gitignore` rules for its build output only.
- **Isolation (owner 12-25): `android/` must never be required to develop,
  build, test or deploy Renard.**
  - No Cargo member, `build.rs`, path dependency or `include_str!` may
    point into `android/`. The workspace `members` list stays explicit
    `crates/*` entries.
  - Rust checks, the Containerfile and the install guide must work with
    `android/` deleted, and without a JDK or Android SDK on the machine.
  - Shared knowledge goes one way only: the app reads the server's
    contract (`/x/openapi.json`, docs). The server never reads files from
    the app.
  - Any app CI job or check is separate and opt-in: it is not one of
    AGENTS.md's required checks until the owner adds it.
  - Nothing in the `android/` tree may be run by the server's build
    scripts or tests.
  - Verify this in android-0 and again in every session that touches the
    repo root: build the Rust workspace with `android/` moved aside.
- **Stack:**
  - Kotlin, Jetpack Compose with Material 3, themed to Renard's look:
    dark-first, colours from `app.css`, the mark from
    `crates/web/assets/renard-mark.svg`.
  - Media3 ExoPlayer, for DASH, HLS and the MediaSession.
  - OkHttp plus kotlinx.serialization, with Retrofit or Ktor client (pick
    one).
  - OkHttp SSE for chat.
  - Coil for images, through Renard's image proxy.
  - Room for the offline cache, WorkManager for notification checks and
    downloads.
  - DataStore for settings, with the session token encrypted using an
    Android Keystore key.
- **Shape:** single activity; screens are feature modules or packages
  with one ViewModel each; a repository layer between screens and the
  API. Keep DI light (manual or Hilt; decide once).
- **API client:** generate the models from `/x/openapi.json`, or write
  them by hand and add a test that checks them against the schema. Either
  way, the schema is the contract: the Rust side keeps
  `crates/api/src/openapi.rs` accurate for every endpoint the app uses.
- **SDK levels:** minSdk 26, targetSdk the current release.
- **No Google services dependency** (no Firebase): notifications come from
  periodic checks, optionally through UnifiedPush later.
- **Tooling:**
  - This machine has Java but no Android SDK, Gradle or adb.
  - Agents may not install anything (owner rule). In the first session,
    check what is available and list what the owner must install (the
    Android command-line tools, a platform, build-tools).
  - Until then, write code that compiles in principle and keep the Rust
    side fully tested.
  - Add `android/` build and test commands to AGENTS.md's checks only
    once the SDK exists.

## API extensions for a first-party app

Extend Renard where the app needs it.
- **Versioning:** put new endpoints under `/x/app/v1/...`, or extend the
  existing `/x/...` routes, but version anything whose response shape
  might change.
- **Caching:** every per-user response must be `private, no-store` in
  `crates/api/src/cache_control.rs`. nginx caches `/streams/*` publicly,
  so per-user data must never live under a public path.
- **Auth:** reuse the bearer session tokens that `viewer_id`
  (`crates/api/src/sabr_proxy.rs`) already accepts.

Candidates, roughly in the order the app needs them:

- **A1. Me and capabilities:** `GET /x/app/v1/me` returns the account, the
  admin flag, the YouTube session state (saved, kept by the keeper, last
  renewal), whether Twitch is linked, and the server's features (SABR on,
  keeper on, downloads, SponsorBlock, DeArrow). The app shows or hides
  features from this, never from guesses.
- **A2. Device sessions:**
  - Sign-in returns a long-lived token tied to a named device.
  - `GET` and `DELETE /x/app/v1/sessions` list and revoke devices.
  - Tokens are only ever shown at creation, like API keys.
- **A3. Watch bundle:** `GET /x/app/v1/watch/{id}` returns everything the
  watch screen needs in one round trip:
  - Metadata, plus the per-user DASH/HLS URL. The URL must play signed in
    for a kept viewer: the same path the web player takes (sabr-web-4),
    authenticated by the bearer token, not a cookie.
  - SponsorBlock segments, DeArrow data, chapters, the resume position,
    up next, and live-chat availability.

  Comments, the transcript and related videos stay separate, lazily
  loaded calls.
- **A4. Media URLs a native player can use:**
  - Confirm that `/x/dash`, `/proxy/sabr/...` and the HLS routes work
    with an `Authorization` header or a signed URL.
  - ExoPlayer can send headers, but download managers and casting
    usually can't, so prefer short-lived signed URLs bound to the session.
  - Check range requests and seeking with ExoPlayer's defaults.
- **A5. Downloads:** server-side muxed or format-pair downloads for video,
  in a quality the user picks; resumable with Range; a list of formats
  and sizes first.
- **A6. Sync with "since" cursors:**
  - Feed items, history, playlists and preferences, with `?since=` or a
    change cursor, so the app syncs deltas into Room.
  - History position updates as a cheap `PUT` the player calls every few
    seconds and on pause. History already stores `position_millis`.
- **A7. Notifications:**
  - `GET /x/app/v1/notifications?since=` returns new uploads and
    go-lives for the user's subscriptions, with per-channel opt-in
    settings stored on the server.
  - WorkManager polls it (15-minute minimum). Live state may also come
    over SSE while the app is open.
- **A8. Errors:** one JSON error shape with a stable `code`
  (`login_required`, `youtube_session_expired`, `bot_check`,
  `unavailable`, ...). This lets the app show "your YouTube cookie
  expired: re-save it" instead of a generic failure.
- **A9. Queue and "continue on another device"** (optional): a server-side
  queue and now-playing state, so phone and web pick up from each other.

For every new endpoint: handler tests, DB tests if it touches storage, an
OpenAPI entry, and `private` caching where the answer is per-user.

## Milestones

One sub-step per session and one commit (one logical change, AGENTS.md). Plan them
in `PLAN.md` under a new "Android app" heading, and fix the order with
the owner's approval if it differs from this list.

1. **android-0:**
   - Record the decision in `docs/DECISIONS.md`.
   - Audit which web features exist and their API coverage:
     `docs/android/API_GAPS.md`, a table of feature → endpoint → gap.
   - Report the tooling check.
   - Write the plan into `PLAN.md`. No app code yet.
2. **api-app-1:** A1 (me and capabilities) and A8 (error codes).
3. **android-1:** project scaffold, theme, server URL plus sign-in, secure
   token storage, the "me" screen.
4. **api-app-2:** A2 (device sessions) and A6 for the feed.
5. **android-2:** feed (groups, filters, live first, cards), channel,
   search, Room cache.
6. **api-app-3:** A3 and A4 (watch bundle and native-player media URLs),
   verified signed-in with a kept session.
7. **android-3:** the player: Media3 DASH and HLS, background playback,
   PiP, SponsorBlock skip, chapters, quality and speed, resume sync.
8. **android-4:** comments, transcript, playlists, queue, history,
   preferences, YouTube cookie screen.
9. **android-5:** Twitch live, VODs and chat (read and send); YouTube live
   chat.
10. **api-app-4 and android-6:** notifications (A7) and downloads (A5).
11. **android-7:** shared-link handling, tablet layouts, polish, a
    release build and signing notes for the owner. The signing key is the
    owner's; never generate or store it.

## Rules specific to this work

- The app talks only to the Renard server the user enters; it never
  contacts YouTube, Twitch or googlevideo directly.
- No secrets in the repo:
  - No signing keys, tokens or real server URLs in code, tests or
    screenshots.
  - The Twitch Client ID stays on the server; the app never needs it.
- Legacy Piped API routes keep their current behaviour. App features go
  into the extended API, never into Piped-shaped responses.
- Every Rust change follows AGENTS.md's checks. Android checks join them
  once the SDK exists.
- Finish each step with a `PLAN.md` update and a `HISTORY.md` entry.
