# Renard — roadmap

Short and current. What we are building and why: `docs/DECISIONS.md`. How it fits
together: `docs/ARCHITECTURE.md`. Reference tables (Piped routes, fields, DB, player…):
`docs/inventory/`. Finished-step logs and old plan text: `HISTORY.md`.

Each step = one session = one commit. Keep this file under ~120 lines: when a phase is
done, collapse it to one line here and move its notes to `HISTORY.md`.

## Done
- Phase 1 — skeleton, models, extractor (vendored rustypipe), config.
- Phase 2 — media/image/manifest proxy.
- Phase 3 — Piped-compatible public API (streams, search, channel, playlists, comments,
  suggestions, trending `[]`, SponsorBlock/DeArrow/RYD relays, DASH manifest).
- Phase 4 — accounts, sessions, subscriptions, feed store + refresher, playlists, history,
  LibreTube sync API (`/meta`, `/v1/*`), import/export.
- Phase 5 — server-rendered web UI: search, channel, watch (Shaka + native fallback,
  SponsorBlock, mini-player, resume, history), comments, playlists (+ remember toggle),
  feed (+ hide watched / new since), subscriptions (+ import/export), YouTube-style URLs,
  `/config` extensions list, browser smoke test (5k).
- Phase 6 — release build verified as a real binary; systemd unit, example config, nginx
  example, `docs/INSTALL.md`; list fields accept missing/`null`. (6.1 dropped.)
- behind-nginx — one client-address rule (`api::client_addr`): the unix socket and a
  loopback TCP peer are always a trusted local proxy; login/registration limits, the
  Secure cookie and the origin checks count the forwarded client; the nginx example
  uses the socket and caches proxied images.
- 7a — Piped compatibility gaps (`/c/{name}`, registered badge, opensearch suggestions,
  `OPTIONS`, `registrationDisabled`).
- review-fix — review bugs: `/proxy` preflight no longer shadowed, outgoing clients get
  connect/read timeouts and bounded https-only redirect policy, `[rate_limit]` validated.
- 7b — `GET /rss/playlists/{id}`: RSS 2.0 playlist feed (`rss_playlist_feed` in
  `feed_rss.rs`, reusing `escape_xml`), content type `application/atom+xml`, cache
  `public, s-maxage=600`, feed link `{public_url_proxy_base}/playlists/{id}`, blank id →
  400, not found → 404 JSON like the other routes. (`/clips/{id}`: built in clips-1,
  2026-12-06, via rustypipe patch 13.)
- web-playlists-1 (12-06) — own playlists in the web UI: `/ui/playlists` (list + create),
  "Save to playlist" on the watch page (htmx, swapped in place), the local playlist page
  `/ui/playlist/<uuid>` (public by link) with the owner's rename/describe, delete and
  remove-video forms. Same rules as the Piped `/user/playlists/*` routes.
- dead-channels — deleted/terminated channels and playlists classify as NotFound (deleted
  playlist → 404), the refresher backs them off (`gone_count`/`gone_since`, 24 h at 3+
  strikes), the subscriptions page shows an "Unavailable" badge, and playlist RSS links
  use the configured public URL.
- x-hls — `/x/hls/{id}.m3u8` (+ variant playlists, `?maxHeight=`, live passthrough).
- sources-2b2b — Twitch live poller (`twitch_live_loop`, 120 s tick, keeps last state on
  error), `twitch_live` table, one feed item per stream (`live-{started_ms}`), live fields
  (`kind`/`live`/`viewers`/`startedMs`) in `/x/feed`, `GET /x/live` (viewers DESC), `live`
  extension, web "Live now" strip + LIVE badge; Piped JSON stays YouTube-only.
- twitch-live-playback — `TwitchSource::playback` (GQL `PlaybackAccessToken` + usher master
  playlist → `model::source::LivePlayback` with parsed variants); `GET
  /x/streams/twitch/{login}` answers live info with our own `playlistUrl` + variant list
  (offline 503, unknown 404); `/x/hls/twitch/{login}[/{quality}]` rewrites both playlist
  levels and `/proxy/twitch/*` streams the media (https, `ttvnw.net`/`jtvnw.net` only);
  `/ui/tw/{login}` is a Shaka page with LIVE badge, title, viewers and a quality selector
  (audio-only included). Twitch stays out of every Piped response.
- yt-patch-2 — SABR inputs exposed: vendored rustypipe patch 8 parses
  `serverAbrStreamingUrl`, `playerConfig.mediaCommonConfig.
  mediaUstreamerRequestConfig.videoPlaybackUstreamerConfig` and per-format
  `lastModified`/`xtags` onto `VideoPlayer`/`VideoStream`/`AudioStream`
  (redacted-fixture tests); `model::streams::Streams`/`PipedStream` carry
  them with `serde(skip)` so the Piped JSON is byte-identical and never
  leaks the signed values (model + convert + `/streams` route non-leak
  tests); `net_sabr_inputs_exposed_by_extractor` proves the anonymous Ios
  client supplies them. No SABR protocol code, no routes, no UI.
- jellyfin-rs extensions (owner-approved 11-20): `/x/feed`, `/x/streams/{service}/{id}`,
  `/x/subscriptions`, Twitch follows + live poller + `/x/live`, per-user API keys,
  Twitch VODs (routes, web pages, chat replay), cleanup parts 1–3.
- Phase 7 (owner order 11-17) — Twitch live/VODs/chat (read + send), YouTube live chat +
  replay, optional ad-free Twitch, audio download, transcripts. Owner checks pending:
  Twitch chat sending and ad-free viewing with a real account (deferred by the owner
  12-09); ad-free warning wording confirmed 12-09.
- Player/UI preferences (prefs-1..4, owner decisions 12-09): per account, in Settings and
  sticky from the player — quality, codec, buffer, subtitles (new Shaka picker), autoplay
  next, theme, feed defaults, collapsed sections; `GET`/`PATCH /x/preferences`.
- Signed-in YouTube (live-signin-1/2, 12-08): checked live with a throwaway account on
  the helper (`server/tests/live_signin.rs`); age-restricted videos get a clear message
  (age-message-1); bot walls are retried signed in from the watch page (watch-signed-in-1).
- Media-server library extensions (lib-1..6, design 12-10, done 12-11): item flags and
  error reasons, channel banner/description, Twitch artwork and `vod`/`ended` kinds,
  `/x/feed/items`, YouTube live; then the media server's answers (history lookup, VOD
  list artwork, `docs/openapi.json`). Design: `docs/design-library-extensions.md`.
- Web UI images through the proxy + popular-image cache (owner 12-14, web-images-1).
- Clippy 1.100 clean (`result_large_err` in `api` and `web`; clippy-1100, 12-19).
- `[proxy] hash_secret` required; nginx `authToken` logging documented (secret-required-1, 12-19).
- SABR full ladder (sabr-ladder-1, 12-19): every rung from the start (index seeding),
  quality switches up/down and seeks on mweb, desktop and IOS; refused streams fall back
  to the plain manifest. Details: `docs/inventory/sabr-wire.md`.
- Rebrand to Renard (rebrand-1, 12-19): the name everywhere (binary `renard`, unit,
  paths, docs, `RENARD_*` test variables) and the web UI on the Ember theme of the
  Foxden family, with a warm light variant; new mark and favicon.
- UX pass 1 (ux-1, 12-20): watch history page, channel subscriber counts and
  collaboration videos fixed (vendored rustypipe patches 15, 16), clearer error and
  no-accounts pages, small text fixes. Further passes: see "Open items" below.
- UX pass 2 (ux-2, 12-20): every live Twitch channel plays (not only followed ones),
  live playback fixed for Twitch's new token `params`; past broadcasts as cards.
- UX pass 3 (ux-3, 12-20): search result-type pills, "Play all" on playlists,
  playlist queue panel beside the player.
- UX pass 4 (ux-4, 12-20): channel sections (Videos/Shorts/Live/Playlists),
  views and dates on channel uploads, Shorts tab parsing fixed.
- UX pass 5 (ux-5, 12-20): quiet "Show replies", mobile header/watch order/tap
  targets, settings order and subtitle picker, Twitch import wording.
- UX pass 6 (ux-6, 12-20): readable SponsorBlock names with a colour legend,
  "Wide player" mode on the watch page.
- Install guide (install-1, 12-20): step-by-step Debian/Ubuntu guide, README,
  container setup (Containerfile + Compose with PostgreSQL).
- Audit rounds and the owner's decision list (12-29/30): correctness,
  performance and security audits (audit-1, audit-perf, audit-sec), then
  the 59 decisions (decisions-b1 … decisions-g): per-client limits,
  read-only RSS feed token, DevTools pipe + Xauthority, player hand-off,
  cheaper manifest signing, nginx compression. Details: HISTORY.md.

## Now (owner-approved 12-24: signed-in SABR, see docs/DECISIONS.md)
Findings: HISTORY.md sabr-web-2. In order:
Nothing queued. Left on purpose (docs/inventory/sabr-wire.md "Browser
behaviour"): preferred formats (Renard's player needs exact codecs), the
rare per-format reports (field 6), the audio-language context, pacing.
Done: sabr-hold (12-27) — the player counts down YouTube's hold (an ad
break when one is scheduled); sabr-start — no waits for segment 0, slow
starts logged. Later (owner: "skip prepping the video early for the
moment"): opening the stream when the page opens, decided from how often
the log shows ad breaks.
Next (owner 12-27): keeper-fetch — the session keeper's Chromium fetches
the signed-in player data (watch page or in-page `get_watch`) for Renard,
once yt-get-watch is live and checked.
Done: rustypipe-fork (12-27) — rustypipe comes from our own fork by git URL, `vendor/`
is gone; yt-get-watch (12-27) — signed-in fetches use the page's `get_watch`
request instead of `player` + `next`; yt-watch-reports (12-27) — signed-in playback reported to YouTube
as the page does (to confirm after deploy: the account's history fills);
sabr-web-6 (12-25) — every WEB request presents the keeper's
browser (headers, sign-in hash, context; TLS left as is, owner 12-25);
sabr-web-5 (12-24) — WEB sessions behave like the browser where
Renard's player allows; sabr-web-3 (12-24) — WEB requests in the browser's layout;
sabr-web-2 (12-24) — wait tickets honoured; sabr-web-1 (12-24) —
session keeper (`[youtube.keeper]`); sabr-web-4 (12-24) — kept viewers
watch every video signed in.

## Twitch in feed and search (owner 12-25, see docs/DECISIONS.md)
- twitch-feed-1 (12-25, done): the web feed merges Twitch broadcasts, All /
  YouTube / Twitch buttons, VOD backfill in the live poller.
- twitch-search-1 (12-25, done): Twitch channels and live streams in
  search (`searchUsers` + `searchStreams`, one page, no VOD search: the
  rest of GQL search needs an integrity token), All / YouTube / Twitch.

## Android app (owner 12-25, see docs/DECISIONS.md)
One sub-step per session. Scope of each: `docs/android/STARTER_PROMPT.md`; gaps A1-A9
and G1-G6: `docs/android/API_GAPS.md`; what must be installed: `docs/android/TOOLING.md`.
- [x] android-0 (12-25) — decision, API audit, tooling report, isolation baseline.
- [x] api-app-1 (12-25) — `GET /x/app/v1/me`, a stable `code` in `/x/` errors, `private,
  no-store` on every per-user `/x/` answer.
- [x] android-1 (12-25) — scaffold, theme, sign-in, token storage, "me" screen; tried
  on an Android 17 emulator against a throwaway server.
- [x] api-app-2 (12-25) — `/x/app/v1/sessions` (named devices, list, revoke, sliding
  expiry), `GET /x/app/v1/feed` (newest first, hands over to `/x/feed`). Offline
  progress batches (A6) move to api-app-3.
- [x] android-2 (12-25) — feed (groups, hide watched, live first, offline cache),
  channel pages with tabs and subscribe, search with suggestions. Videos and
  playlists open the server's web page until android-3 and android-4.
- [x] api-app-3 (12-25) — A3 watch bundle (`/x/app/v1/watch/{id}`, fetched as the
  viewer), A4 media requests tested with the app's header, A6 offline progress
  (`/x/app/v1/progress`). Not tried yet: playback with a real kept session.
- [x] android-3 (12-25) — player: DASH/HLS, background, PiP, SponsorBlock, chapters,
  resume, offline progress. Not tried yet: a kept YouTube session, Android below 17.
- [x] android-4a (12-25) — comments with replies, transcript, links and times in text,
  autoplay, settings (the web UI's preferences; skipping per device).
- [x] android-4b (12-25) — history, playlists and their queue, YouTube cookies.
- [x] api-app-5 (12-25) — G1 ad-free token (`/x/twitch/session`), G2 positions of past
  broadcasts (`/x/app/v1/progress`).
- [x] android-5 (12-25) — Twitch live, past broadcasts, chat, YouTube live chat and replay,
  Twitch account screen. Not tried yet, for want of an account: linking, sending, the
  ad-free token.
- [x] api-app-4 (12-25) — A7 notifications (`/x/app/v1/notifications`), A5 downloads
  (`/x/download/{id}/formats`, `/x/download/{id}/video`).
- [x] android-6a (12-25) — notifications: new videos and started streams, per channel.
- [x] android-6b (12-25) — downloads: qualities or only the sound, watched without a network.
- [x] android-7a (12-25) — YouTube and Twitch links shared with or opened in the app.
- [x] android-7b (12-25) — tablet layouts, a shrunk release build, signing notes
  (`docs/android/RELEASE.md`). Not tried yet: any real phone or tablet.
- [x] android-8 (12-25) — audio only: no video reaches the phone. Not tried yet: a SABR
  stream of a kept session.
- [x] android-9 (12-27) — the app sends watch reports and counts down YouTube's wait before
  a video. Not tried yet: a real wait, and reports of a signed-in viewer.
- [x] android-10 (12-28) — playing on in the background: also when the user leaves while a
  video loads, and after a pause in which Android ended the service.
Every api-app step also adds its routes to `docs/openapi.json` (G3). A9 is optional.

## Later (after Phase 7, decided)
- Player extras: storyboards, loudness normalisation, auto-translated subtitles, audio-only,
  PiP, sleep timer; clickable timestamps (done: rich-text-1, 12-07; sleep
  timer + audio-only done: player-extras-1; storyboard preview while
  seeking done: player-extras-2; loudness normalisation done:
  player-extras-3, 12-07). Auto-translated
  subtitles blocked for now: YouTube answers caption requests with `tlang`
  with 429 "Sorry" from both a cloud and a home address (12-07), while the
  same captions untranslated load fine; likely needs a timedtext PO token.
  Retried 12-19 from the owner's desktop (residential): still 429, also with a
  botguard content token as `pot` (with and without `c=WEB`) on the
  caption URL `/streams` returns; untried: a caption URL from a WEB-client player
  response.
- Feed paging/filters + `/x/streams?ids=`: was tied to the LibreTube fork, which the
  Android app replaces (12-25); see "Android app" above.
- Admin health/metrics (done: admin-metrics-1, 12-07 — `/ui/admin` +
  `/x/admin/overview`). Server-side SABR only if the canary test fires.
- Audio track picker (owner 12-26, to plan later): choose the audio
  track by hand from the ones the video has: original, dubs, and
  YouTube's stable-volume (`drc`) and voice-boost (`vb`) variants. Today
  SABR plays any original variant; a live session got the voice-boost
  one (fix-dub-track, docs/inventory/sabr-wire.md "Audio track tags").

## Open items
- Owner decision: should IOS/MWEB SABR redirects also keep the target's
  query, as WEB sessions do since sabr-web-5 (docs/inventory/sabr-wire.md
  "Browser behaviour")?
- `prefer_sabr` default: decide after a while of daily use.
- LIVE badges for YouTube items in the subscription feed.
- Not done on purpose: SponsorBlock segments drawn on the seek bar itself
  (the player uses the browser's native controls; the bar under the video
  plus the legend stands in); hiding "Sign in" on a no-accounts instance
  (`layout()` has no state and 32 call sites).
- BBB's own SABR session lacks audio (it falls back to plain links; not
  investigated).
- The vendored rustypipe unit test
  `image_view_ol_deserializes_mixed_overlay_shapes` fails (also before
  lib-2; vendor tests are outside the checks).

## Known gaps
- decisions-def (12-30) to confirm on live traffic: the 48 MiB SABR
  segment cap (sabr-4k-cap, raised from 16 MiB after a 2160p AV1 video
  stopped at one segment) against more 4K videos; whether a
  comment token kept from a guest `/streams` answer is accepted for other
  visitors (the code falls back when not); a 5,000-video playlist import
  now takes about 4+ minutes (paced), possibly past nginx's proxy timeout;
  the first guest after an idle hour gets plain links while the attestor
  starts.
- fix-resume-refetch (12-31): that YouTube refuses a repeat signed-in
  request for a video the account just fetched is inferred from two live
  cases, not confirmed; a resume past 3 h, or after the server restarts,
  still asks again. After a signed-in refusal on a bot-walled address
  the guest fallback is IOS links, which die after about a minute.
- YouTube live: the playlist of a stream that has run for hours is large (about 900 KB
  measured, uncompressed) and is loaded again every few seconds: in audio only far
  more than the sound itself.
- Twitch puts ads with a picture into its `audio_only` stream too, so audio only saves
  nothing while they run (about 30 s at the start without the ad-free token).
- `GET /x/twitch/link/{linkId}` asked too early answers 429 with milliseconds in
  `Retry-After`, which counts seconds. The body's `interval` is right; the app uses it.
- Security audit 12-14, decided 12-19 (docs/DECISIONS.md): `?authToken=` in nginx
  logs is the operator's to configure (INSTALL.md); `hash_secret` is required
  (secret-required-1); `qhash` is 128 bits (32 hex characters; DECISIONS.md).
- Age-restricted videos cannot play, even signed in (12-08): the cookies unlock them
  (desktop WEB client only), but YouTube answers their SABR session with protection
  status 2 → 3 for tokens from automated environments; a headless browser fails the same
  way. Owner decision: show a clear message (age-message-1). Details: HISTORY.md
  (live-signin-2, age-message-1).
- `membersOnly` / `ageRestricted` stay `null` in `/x/feed` until a player answer for the
  video is seen or its listing shows a members-only badge (lib-1/2), or the optional
  `[feed] check_new_items` background check has run.
- The guest smoke fails its watch checks while YouTube bot-walls the
  test address for guests; `net_browser_ui_smoke_signed_in` (12-27) runs
  the same checks signed in and passed 24/24. Guest-only network tests
  (plain links, the default path, the SABR canary's plain formats) still
  meet that wall: a signed-in fetch has no plain links to test.
- Browser smoke `net_browser_ui_smoke` (16 checks) needs YouTube: from the cloud address
  every YouTube check fails while YouTube answers it 403. The owner's desktop runs it
  (16/16, 12-19). `autoplay_next` failed once in three runs (12-11). It has no
  `#[ignore]`: it runs in the regular suite when `RENARD_BROWSER_RUNNER` is set
  (docs/dev-environment.md).
  The mini_player window suppresses only Chromium's single-use-MSE-blob
  `ERR_FILE_NOT_FOUND` on `blob:` URLs during a boosted swap (playback verified).
- Live badges: search, channel and related-video cards show LIVE from rustypipe's
  `is_live` (live-badge-1, 12-08); feed cards and the "Live now" strip use
  `youtube_live` (12-11), which only knows streams the Live-tab checks have seen.
