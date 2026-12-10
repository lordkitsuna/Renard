# Readiness audit — first deploy (readiness-1)

Audited at commit `2b6c69f` (main, 2026-11-30). Method: release build, live smoke
server on 127.0.0.1 against a throwaway database schema with live YouTube, curl
flows for every API surface, a headless-Chromium UI probe, static reading of
`deploy/`, `docs/`, and a route-by-route comparison against `docs/inventory/api-routes.md`
(54 route rows) and the Piped Svelte frontend (`reference/Piped`). No product
code was changed by this audit.

## Blockers

1. **`docs/INSTALL.md` "First user" creates a non-admin.** *(fixed in readiness-2)* The documented command
   `./rustpiped create-user <name>` omits `--admin`, so the household's first
   account has no admin rights; `crates/server/src/cli.rs` only grants admin via
   `create-user <NAME> --admin`. Repro: follow INSTALL.md §First user, then check
   the `users` row — `is_admin` false. Fix: add `--admin` to the example. (Docs-only
   fix; the CLI itself is correct.)
2. **Live SABR playback: manifest + inits work, media push does not
   start — yt-sabr-3d.** After yt-sabr-3b2 a real anonymous session
   pushes FIM + init + `sidx` for the formats YouTube selects,
   `/x/dash` emits a complete SegmentList (38 video + 22 audio rows
   measured live) before any media, and `net_sabr_http_end_to_end`
   serves both inits as valid fMP4. yt-sabr-3d aligned the request to
   the verified reference client (same Innertube identity as the player
   response, active tracks in field 2 on playback, full ClientAbrState,
   playback state on every follow-up, buffered ranges): still zero
   non-init media parts in three live runs, so the first video segment
   504s. Protection status is 1 (ok — not an attestation refusal) and
   the server demonstrably parses our field-2 selection (a cross-identity
   attempt gets `sabr.no_audio_selected`), so the remaining hypothesis is
   session attestation (PO token bound to an attested player) — the
   PO-token follow-up (evidence in docs/inventory/sabr-wire.md
   "yt-sabr-3d"; the test stays ignored with that reason). The
   serving layer (signed routes, manifest, Range, cache policy) is
   built and offline-tested. Plain `/streams` URLs and the
   byte-range `/x/dash` manifest are unaffected and remain the default
   (`prefer_sabr` off), and are now browser-verified end to end
   (yt-sabr-3c, 12-03: `net_playback_default_path` — Shaka on `/ui/watch`
   plays + seeks both test videos, `/streams` and proxied DASH segments
   validated byte-level; see the Counts section of docs/inventory/tests.md).
   yt-sabr-4b (12-06) ran the PO-token path live: the pinned
   `rustypipe-botguard` v0.1.2 binary works (version probe + content token
   mint pass), but the web-family player response (MWEB and desktop) cannot
   be fetched at all: the vendored rustypipe 0.11.4 deobfuscator no longer
   reads YouTube's current player JS (`Deobfuscation("could not extract sig
   fn name")`, player 05692067; upstream rustypipe has had no deobfuscator
   change since 2025-04). So no web-client SABR session can start yet; the
   next step is a maintained player-JS challenge solver.
   yt-sabr-4c (12-06) added it (vendored yt-dlp-ejs solver in QuickJS,
   owner-approved) plus the SABR-only player mapping and the SABR URL `n`
   transform: live from a stable IP (the MacBook) an MWEB + PO-token SABR
   session now gets HTTP 200, init + WebM Cues for its formats, and real
   media pushes — the first media ever. Remaining gap: YouTube starts at a
   low format (243) and ramps up toward the head-of-ladder state we report
   (271), so later segments of the manifest's format never arrive; next is
   pinning the active format to what the player requests (yt-sabr-4d).
   yt-sabr-4d (12-06) closed it: format pinning, field 2 limited to
   initialized formats, SABR context echo (parts 57/59, needed by desktop),
   drives that wait for a delivering response to go quiet, and a fix for a
   stream waiter that spun after its first wake-up and starved the session
   (the cause of the earlier stalls). `net_sabr_http_end_to_end` now passes
   live with botguard for BOTH web clients — MWEB (VP9 360p) and desktop
   (VP9 up to 2160p), Opus audio — manifest, inits, segments, range and
   seek. A headless-browser run of `/ui/watch` with `prefer = true` (same
   day) plays and seeks for both clients after three fixes the Rust tests
   could not see: a DASH-valid `SegmentList` (Initialization element +
   SegmentTimeline), seeks no longer counted as redirect loops, and the
   driver parks instead of failing once YouTube has nothing more to push. `prefer_sabr`
   stays off by default; SABR needs botguard and an egress IP googlevideo
   accepts.
   yt-sabr-4a (12-03) built the PO-token plumbing:
   explicit-only `rustypipe-botguard` sidecar wiring, content tokens into
   every SABR request + `pot=` on init fallbacks, configurable MWEB/desktop
   SABR player client with matching identity — all offline-tested with a
   fake sidecar; live validation (MWEB then desktop, `prefer` on) is
   yt-sabr-4b and stays behind this blocker until then.

## Should fix soon

1. **`GET /clips/{clipId}` not implemented** *(fixed in clips-1, 2026-12-06:
   `{"videoId"}` via `navigation/resolve_url`, cached `immutable`; the web UI
   also redirects `/clip/<id>` links to the watch page)* (the only Piped route not built).
   Upstream resolves a Shorts clip link to its video; clients get 404 on
   `youtube.com/shorts/<id>/...` clip URLs pasted into clients. Listed as a known
   gap in `PLAN.md`; upstream `StreamHandlers.java:314`.
2. **`/search` filter subset returns 400.** *(fixed in readiness-2: all Piped filter names accepted, unknown degrades to `all`)* `crates/model/src/search.rs` accepts
   only `all|videos|channels|playlists|music_*`; Piped also accepts `streams`,
   `shorts`, `films`, `shows`, `podcasts` (observed live: `?filter=shorts` →
   400 `unknown search filter`). A client using those filters hard-fails instead
   of degrading. Verified 2026-11-30.
3. **`/channels/tabs` request format differs from upstream.** *(fixed in readiness-2: both formats accepted)* We decode `data`
   as plain JSON `{"channelId":…,"tab":"shorts|livestreams|playlists"}`
   (`crates/extractor/src/channel_convert.rs:135`); upstream Piped clients send
   base64-encoded `[["live","UC…"]]` pairs. A Piped-frontend or LibreTube client
   that calls this endpoint will 400. Needs a decision: accept both formats or
   document the divergence.
4. **Error-body shape differs from Piped.** We return
   `{"error":<kind>,"message":<text>}`; Piped returns `{"error":<text>}`. Clients
   that render `error` as a string will print `null`/`[object]`. Also, per
   DECISIONS.md an unavailable video returns **500** with kind `unavailable`
   where Piped returns 404 (observed on live streams: 500
   `{"error":"unavailable","message":"This live stream recording is not available."}`).
5. **No logging beyond startup/shutdown.** *(fixed in readiness-2: access log + warnings, `log_level`/`RUST_LOG`)* The server prints only a few lines
   (`rustpiped database ready`, `rustpiped listening on …`, `rustpiped shutting
   down (SIGTERM)`) and installs no `tracing` subscriber: no request log, no
   error/warning output, no log level. After a bad extraction or proxy failure
   the journal is silent. Biggest operational gap for a self-hosted first deploy.
6. **No `--version` and no config-check.** *(fixed in readiness-2: `--version` and `check-config`)* `crates/server/src/cli.rs` has no
   `.version()`, so `rustpiped --version` fails; there is no
   `rustpiped check-config` — a bad config only surfaces as a startup panic in
   the journal. Version reporting also means `/version` (below) stays unanswerable.
7. **`/ui/watch` autoplay path shows a transient `AbortError`** in the console
   *(not reproducible as of yt-sabr-3c, 12-03)*. The new playback check
   (`crates/server/tests/browser_playback.rs`, `net_playback_default_path`)
   counts console errors and `AbortError` mentions on every run:
   `dQw4w9WgXcQ` and `jNQXAC9IVRw` with autoplay allowed and with the block
   policy emulated all produced **0 console lines, 0 errors, 0 AbortError
   mentions**; the muted-retry path and its Unmute button work (the video
   plays muted and unmutes on click). Note for reproducers: headless
   Chromium here IGNORES `--autoplay-policy=user-gesture-required` (probe
   recorded in `tests/browser/playback_check.cjs`), which is why the check
   emulates the `NotAllowedError` rejection instead. If phones/desktops show
   the old symptom, reopen with the device console attached.
8. **WebM formats in `/x/dash` have no usable DASH index** *(found in
   yt-sabr-3c, 12-03; NOT REPRODUCED and not a defect in yt-dash-webm-1,
   12-03 — closed)*. The 3c observation (rep `278`, indexRange `700-767` ->
   `62 e2 c5 c1`, neither sidx nor Cues) does not reproduce. Live evidence
   (jNQXAC9IVRw, same video): through our proxy the rep-278 BaseURL (which
   carries `itag=278&mime=video/webm&clen=185292`) returns initRange 0-216
   starting `1a 45 df a3` (EBML) and indexRange 217-265 starting
   `1c 53 bb 6b` (Matroska Cues, 3 CuePoints; first cluster at 266, right
   after the Cues). The proxy is body-transparent: it forwards the upstream
   query verbatim, converts the client `Range` header into googlevideo's
   `range=` query parameter and relays the bytes unmodified
   (`crates/proxy/src/video_playback.rs`), so those bytes are YouTube's
   own. Our manifest wiring is pass-through (`piped_streams.rs` ->
   `dash_manifest.rs`) with no format mix-up. *Correction (yt-sabr-4c,
   12-06):* the IDs this item first called "YouTube-remapped" (Segment
   `18 53 80 67`, CueTrack `0xf7`, CueClusterPosition `0xf1`, Cluster
   `1f 43 b6 75`) are the STANDARD Matroska IDs; the "standard" values
   quoted beside them were wrong. YouTube's DASH WebM is standard. The
   real defect was ours: `crates/sabr/src/segment_index.rs` read the
   cluster position from `0xf7` (CueTrack) and gave up on a Segment whose
   declared size runs past the init push — both fixed in yt-sabr-4c. The
   playback check validates WebM reps as WebM (EBML init, Cues parsed,
   first clusters fetched and shape-checked; it accepts both ID sets) and
   fails with the index's first bytes in the message if a future manifest
   ever carries a non-Cues indexRange.

## Nice to have

1. **nginx caches all of `/proxy/` for 1 h** *(scoped 2026-12-06: the example
   now gives `/proxy/sabr/` and `/proxy/twitch/` their own uncached,
   unbuffered locations; the 1 h cache covers only the image paths)* (`deploy/nginx.example.conf`
   `location /proxy/`, `proxy_cache_valid 200 1h`, `proxy_cache_use_stale error
   timeout`). Currently safe: Twitch live playlists are sent `private, no-store`
   (`crates/api/src/twitch_hls.rs:29`) which nginx honours, no proxy response
   sets cookies, and `/proxy/videoplayback` has its own cache-less location. But
   the rule is a shared 1 h cache for everything else under `/proxy/`; consider
   scoping it to images/thumbnails explicitly.
2. **`/trending` always returns `[]`** (YouTube discontinued the trending feed;
   verified live). Matches Piped's own deprecation, but a home page built on it
   looks empty — our `/ui/` home already prefers the feed.
3. *(documented 2026-12-06 in docs/inventory/api.md "Usage notes")* **`/rss/playlists/{id}` covers public YouTube playlists only** — a user's own
   (UUID) playlist 404s by design; the web UI shows own playlists at
   `/ui/playlist/<uuid>` but links no RSS for them, but the split is easy to
   trip over; worth one sentence in the API docs.
4. *(documented 2026-12-06 in docs/inventory/api.md "Usage notes")* **`/sponsors/{id}` needs `category=["sponsor"]`** (JSON-array parameter, the
   LibreTube form) — a bare `category=sponsor` is rejected. Fine for LibreTube,
   surprising for hand-written calls; document it.
5. **Backup/upgrade docs are thin**: *(fixed in readiness-2: pg_dump/pg_restore + upgrade/rollback sections)* `docs/INSTALL.md` §Backups says what to back
   up (database + config; `data_dir` recreatable) but gives no `pg_dump` command,
   no restore procedure, and no binary-upgrade/rollback section (migrations are
   applied automatically at startup and are forward-only).
6. **UI gaps vs the Piped frontend** (several already deferred by decision — see
   table B; re-checked 2026-12-06): *(playlist management built in web-playlists-1:
   create, rename, delete, add from the watch page, remove)* no trending page,
   subscription groups have a UI now (sub-groups-1). (History
   and import pages exist now.)
7. **`docs/INSTALL.md` vs `deploy/config.example.toml` disagree on listen mode**
   ("TCP default, recommended" vs "unix socket recommended"). Pick one voice.
   *(fixed in readiness-2: unix socket behind nginx is the recommended voice in both)*

## Table A — Piped API route compatibility (54 route rows in docs/inventory/api-routes.md)

Verified live 2026-11-30 against the smoke server unless marked *static*.

| Status | Count | Routes |
|---|---|---|
| Implemented, compatible | 46 | `/clips/{id}` (clips-1) `/register` `/login` `/logout` `/user/delete` `/user/playlists` `/user/playlists/{create,add,remove,rename,delete,description}` `/subscribe` `/unsubscribe` `/subscribed` `/subscriptions` `/subscriptions/unauthenticated` (GET+POST) `/feed` `/feed/rss` `/feed/unauthenticated` (GET+POST) `/feed/unauthenticated/rss` `/import` `/import/playlist` `/playlists/{id}` `/nextpage/playlists/{id}` `/streams/{id}` `/channel/{id}` `/c/{name}` `/user/{name}` `/@/{handle}` `/nextpage/channel/{id}` `/suggestions` `/opensearch/suggestions` `/nextpage/search` `/comments/{id}` `/nextpage/comments/{id}` `/registered/badge` (302) `/dearrow` `/healthcheck` `/config` `OPTIONS /*` `/` (redirect) `/trending` (`[]`, see Nice-to-have 2) `/search` (base filters) `/sponsors/{id}` (see Nice-to-have 4) |
| Implemented, with differences | 2 | `/channels/tabs` (both JSON `data` and upstream base64 accepted since readiness-2) `/rss/playlists/{id}` (public YT playlists only — Nice-to-have 3). Plus global: error-body shape & 500-vs-404 (Should-fix 4) |
| Not built by decision (docs/DECISIONS.md "API: Not built") | 6 | `/version`, `/webhooks/pubsub` (GET+POST), `/storage/{stat,put,get}` |
| Missing (not decided away) | 0 | — (`/clips/{id}` built in clips-1) |

(46 + 2 + 6 + 0 = 54 inventory rows; the two GET+POST pairs and the two
webhook rows each count as two.)

Non-Piped surface also verified live: `/x/*` (history, export/import incl.
Takeout, feed, streams, live, subscriptions, api-keys, twitch), `/x/hls/*`,
`/x/dash/{id}` (requires `.mpd` suffix), ltsync `/v1/*` + `/meta` (login,
subscriptions, watch_history, playlists, playlist_bookmarks), `/x/history/settings`.
DASH segment fetch through `/proxy/videoplayback` with `Range: 0-1023` →
206, 1024 B, `video/mp4`.

## Table B — Web UI vs Piped frontend

Our pages (all returned HTTP 200, zero console errors in the probe, logged in):
`/ui/` home, `/ui/search` (filter bar, load-more), `/ui/watch` (player with
chapters, comments + replies pages, related), `/ui/channel/{id}`, `/ui/feed`
(newest-first + group-by-channel view), `/ui/subscriptions` (+ `/export`
download page), `/ui/playlist/{id}`, `/ui/settings`, `/ui/login`,
`/ui/tw/{login}`, `/ui/tw/v/{id}` (Twitch live/VOD).

| Piped frontend feature | rustpiped status |
|---|---|
| Home/Trending grid | Feed-based home; no trending page (upstream feed dead) |
| Search + filters + suggestions + history | Search + filters + load-more ✓; no search history |
| Channel page (tabs, playlists, subscribe) | ✓ (subscribe via account; no channel groups/RSS button) |
| Watch: PiP, audio-only, sleep timer, storyboard scrub, clips, subtitle translation | Not built — deferred by DECISIONS.md (storyboards, loudness, auto-translated subs, audio-only, PiP, sleep timer); transcript ✓ (transcript-1) and audio download ✓ (audio-download-1) |
| Watch: chapters, segments, resume, related | Chapters + related + resume ✓ (segments markers: verify on device) |
| Feed tabs (all/videos/streams/shorts), hide-watched, paging | Single feed + group-by-channel; no tabs/filters — feed paging deferred by decision |
| Playlist play UI | View + play ✓; own playlists: create, rename, delete, save from the watch page, remove ✓ (web-playlists-1) |
| History page | ✓ `/ui/history` |
| Subscriptions: groups, import/export, add channel | Groups ✓ (`/ui/subscriptions/groups`, feed chooser — sub-groups-1); export + import pages ✓ (`/ui/subscriptions/export`, `/ui/subscriptions/import`, `/ui/import/twitch`); add-channel via search ✓ |
| Preferences (~42 options) | `/ui/settings` Preferences (prefs-1..4): quality, codec, buffer, subtitles, autoplay next, theme, feed defaults, collapsed sections; per account (guests: per browser) |
| Import page (Piped/OPML/YouTube Takeout) | ✓ `/ui/subscriptions/import` (all three formats; also via POST API) |
| Login/Register | ✓ (register via settings/CLI; Piped-style register page not replicated) |

## Verified operational facts

| Fact | Result |
|---|---|
| Release build | 0 warnings; `target/release/rustpiped` 39.7 MB |
| Idle memory | ~13 MB RSS; ~32 MB after search/watch/proxy traffic + restart cycle |
| DB growth | smoke schema (1 user, 1 sub, 30 feed items, sessions, history): 848 kB |
| Restart | SIGTERM → clean "shutting down"; token + feed survive restart (sessions in DB); refresher resumes |
| Migrations | 4 migrations auto-applied on startup; forward-only |
| Health | `/healthcheck` → `OK`; startup log lines as quoted above |
| Register→subscribe→feed | New user, subscribe, 30-item feed in <10 s; RSS + Atom both 200 |
| Logout | Token revoked immediately (401 after) |
| Concurrency/limits | Login rate limiter + inbound limit middleware present (static) |
