# rustpiped — roadmap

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

## Now (in order; owner-approved 11-20, see docs/DECISIONS.md "jellyfin-rs backend extensions")
1. **sources-2b** — `/x/feed` (discovery-time order, opaque cursor),
   `/x/streams/{service}/{id}`, `/x/subscriptions` done (2b1); Twitch follows done
   (2b2a: paste import, unfollow, service-correct feed matching); Twitch live poller +
   `/x/live` + live items in `/x/feed` + web live strip done (2b2b).
2. **api-keys** — per-user keys (`Authorization: Key …`), per-key rate-limit bucket.
   Done (11-23: hashed keys in `api_keys`, `Authorization: Key` accepted wherever
   tokens are, session-only for key management/logout/account delete, `/x/api-keys*`
   + `/ui/settings` section, per-key inbound bucket, `apiKeys` extension).
3. **Twitch VODs** (`expiresAt`, muted segments), then chat. (Live playback done:
   `TwitchSource::playback` + `/x/streams/twitch/{login}` + `/ui/tw/{login}`. Source
   layer done (twitch-vod-1a): `TwitchSource::list_vods` (plain `videos` connection +
   offset cursor — the persisted tower query's cursor is integrity-challenged off-
   browser) and `vod_playback` (persisted VOD token → usher `/vod/{id}.m3u8`; expiry =
   publish + 60 days; muted segments not exposed to the public web client id).
   Routes done (twitch-vod-1b): `/x/streams/twitch/vod/{id}`,
   `/x/hls/twitch/vod/{id}.m3u8` + variant playlists via `/proxy/twitchvod/`
   (qhash-signed, `*.cloudfront.net`, media-suffix allow-list, no redirects),
   `/x/channels/twitch/{login}/videos`, `twitchVods` capability.
   Web pages done (twitch-vod-2): `/ui/tw/v/{id}` VOD page (metadata +
   "expected to be available until" + muted note + Shaka VOD island with
   resume under `rp:pos:tw:<id>` and k/space/arrow keys), "Past broadcasts"
   with a plain `?cursor=` link under `/ui/tw/{login}`. Chat hub + SSE route
   done (twitch-chat-2a): `api::ChatHub` (one shared upstream per channel,
   caps, backoff, idle grace; fake connector in tests) +
   `GET /x/chat/twitch/{login}` SSE + `chat` capability. Read-only chat panel
   done (twitch-chat-2b): `chat_section` on the live + offline twitch pages +
   `chat.js` island (EventSource, textContent-only rendering, code-point
   emotes via proxy, 200-node cap). Badges + BTTV/FFZ/7TV done (3). Chat
   sending backend done (twitch-send-1): device-code linking + Helix send
   behind the `TwitchChatSend` seam, encrypted `twitch_accounts` rows,
   `/x/twitch/*` + `/x/chat/twitch/{login}/send`, `chatSend` extension,
   `[twitch] token_key`.) Web UI done (twitch-send-2, 12-06): settings
   "Twitch chat" section (device-code link, check, unlink) + send box
   under the Twitch chat panel. VOD chat replay panel done (twitch-vod-chat).
4. **cleanup (part 3)** — done (cleanup-3): `subscriptions.rs` → `subscriptions/{types,resolve,handlers,html}.rs`,
   `sources/src/twitch.rs` → parent + `twitch/{usher,status}.rs` + `twitch/tests.rs` (inline tests moved out);
   `player.js` mini split already shipped in 5f-1 (`player-mini.js`), `player.js`/`chat.js` are single stateful
   IIFEs — not splittable as pure moves.
   (Parts 1–2 done: absolute RSS/Atom links, deleted playlist 404, `/c` cache header,
   session sweep + cap; no `#[allow]`, `mod.rs` → named modules, splits.)

## Phase 7 — Twitch and the rest (owner order, 11-17)
1. **Sources design** (with the owner, before code): a source layer for items
   (video | live | vod), live status, channel uploads and chat, shared by YouTube and Twitch.
   Scaffolding built (`crates/sources`: `Source` trait + `YouTubeSource`, shared types in
   `model::source`); nothing calls it yet.
2. **Twitch**: playback (GQL token → HLS, proxied), live status in the combined feed (live
   pinned first), VODs, clips, low latency, theater mode. (2a done: `TwitchSource` in
   `crates/sources` — public web GQL `users` query: `resolve_channel` + batched `live_status`
   (100/batch); live `playback` done (twitch-live-playback: GQL token → HLS, proxied);
   `channel_items` and VOD playback still Unavailable.)
3. **Chat** (YouTube live chat in the web UI done: youtube-chat-2; YouTube
   chat replay done: youtube-chat-3, 12-07): one relay for Twitch chat (read; send via device-code login; emotes, badges,
   notices, BTTV/FFZ/7TV) and read-only YouTube live chat / chat replay.
4. **Optional ad-free Twitch** via a pasted, encrypted per-user session token.
   Built (twitch-adfree-1, 12-07; warning wording is a draft for the owner;
   not yet tried with a real Twitch account).
5. **Audio download** and **transcripts** — done (12-06): transcript-1
   (`/x/transcript/{id}` + watch-page section with in-place seeking) and
   audio-download-1 (`/x/download/{id}/audio` + "Download audio" link).

## Later (after Phase 7, decided)
- Player extras: storyboards, loudness normalisation, auto-translated subtitles, audio-only,
  PiP, sleep timer; clickable timestamps (done: rich-text-1, 12-07; sleep
  timer + audio-only done: player-extras-1; storyboard preview while
  seeking done: player-extras-2; loudness normalisation done:
  player-extras-3, 12-07). Auto-translated
  subtitles blocked for now: YouTube answers caption requests with `tlang`
  with 429 "Sorry" from both a cloud and a home address (12-07), while the
  same captions untranslated load fine; likely needs a timedtext PO token.
- Feed paging/filters + `/x/streams?ids=` together with the LibreTube fork work.
- Admin health/metrics (done: admin-metrics-1, 12-07 — `/ui/admin` +
  `/x/admin/overview`). Server-side SABR only if the canary test fires.

## Known gaps
- Signed-in YouTube (live-signin-1, 12-08, throwaway account on the
  helper): the cookies sign in and unlock age-restricted videos, but only
  through the desktop web client (signed-in fetches now always use it;
  MWEB kept the age wall). Playing them is still blocked: the answer is
  SABR-only, and YouTube answers the age-restricted SABR session with
  protection status 2 (attestation pending) whether the token is bound to
  the account's datasync ID or to the video, while the same account's SABR
  session on an ordinary video gets status 1.
  Reference run (12-08, headless Chromium on the helper, same account):
  the real web player behaves the same — status 2 with media for about
  10 MB (the grace allowance), then status 3 and no more media — even
  after it upgraded from a 10-byte cold-start token to a full 97-byte
  BotGuard token. So the token is graded on the environment: tokens from
  automated environments pass for ordinary videos, not for age-restricted
  ones. Making an automated browser look non-automated was ruled out
  (bot-detection evasion). Owner decision (12-08): accept the gap and
  say so clearly (age-message-1): the watch page answers an
  age-restricted video with a 403 "Age-restricted video" page and a
  "Watch on YouTube" link, and the API answers `AGE_RESTRICTED_MESSAGE`
  instead of YouTube's "Sign in to confirm your age". Not pursued:
  minting the token in the viewer's browser; using the grace allowance.
- The feed-contract routes (`/x/feed`, `/x/streams/{service}/{id}`) report
  `membersOnly` and `ageRestricted` as `null` (YouTube carries no such flags in the
  data we store; fill in when a source exposes them).
- Browser smoke `net_browser_ui_smoke` now passes all 9 checks (11-25). The five
  known_broken failures were a Puppeteer-vs-Playwright bug in `tests/browser/ui_smoke.cjs`
  (multi-arg `page.evaluate` drops args; only the first is passed), plus one real bug:
  the Shaka path never attached the `rp:pos:` save listeners. The mini_player window
  suppresses only Chromium's single-use-MSE-blob `ERR_FILE_NOT_FOUND` on `blob:` URLs
  when the live `<video>` is re-parented during a boosted swap (playback verified).
- Live badges: the web UI shows none for stream items (no positive live signal yet).
