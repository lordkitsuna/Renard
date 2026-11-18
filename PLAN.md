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
- 7a — Piped compatibility gaps (`/c/{name}`, registered badge, opensearch suggestions,
  `OPTIONS`, `registrationDisabled`).

## Now (in order)
1. **review-fix** — bugs from the 11-17 code review: the 7a `OPTIONS` layer answers
   `/proxy/*` preflights without CORS (third-party players); shared reqwest client has no
   connect/read timeouts and follows redirects to any host; `[rate_limit]` values of 0 are
   not validated (`max_concurrent = 0` blocks every extractor call).
2. **5k-fix** — the 6 known_broken browser checks (playback stalls in the smoke flow,
   failed `/proxy/videoplayback` requests, mini-player not advancing, resume position,
   play/pause key) and the header overflow at 390 px.
3. **behind-nginx** — a unix-socket peer counts as the trusted local proxy (forwarded
   headers, `Secure` cookie, per-client limits); login limiter uses the forwarded client
   address; nginx example recommends the unix socket and caches proxied images.
4. **7b** — `/rss/playlists/{id}`; `/clips/{id}` if the extractor can resolve clips.
5. **cleanup** — `mod.rs` files with implementation, leftover `#[allow]`s, poisoned-mutex
   handling in `login_limit.rs`, files far over 300 lines, `/c/{name}` cache header,
   deleted playlists answering 502 instead of 404, expired-session sweep + per-user cap.

## Phase 7 — Twitch and the rest (owner order, 11-17)
1. **Sources design** (with the owner, before code): a source layer for items
   (video | live | vod), live status, channel uploads and chat, shared by YouTube and Twitch.
2. **Twitch**: playback (GQL token → HLS, proxied), live status in the combined feed (live
   pinned first), VODs, clips, low latency, theater mode.
3. **Chat**: one relay for Twitch chat (read; send via device-code login; emotes, badges,
   notices, BTTV/FFZ/7TV) and read-only YouTube live chat / chat replay.
4. **Optional ad-free Twitch** via a pasted, encrypted per-user session token.
5. **Audio download** and **transcripts**.

## Later (after Phase 7, decided)
- Player extras: storyboards, loudness normalisation, auto-translated subtitles, audio-only,
  PiP, sleep timer; clickable timestamps.
- Feed paging/filters + `/x/streams?ids=` together with the LibreTube fork work.
- Admin health/metrics. Server-side SABR only if the canary test fires.

## Known gaps
- 6 browser smoke checks known_broken (see Now 2); header overflow on phones.
- Live badges: the web UI shows none for stream items (no positive live signal yet).
- `/c/{name}` lacks upstream's `Cache-Control: public, max-age=600`.
- Deleted playlists answer 502 (extractor reports "unavailable", not "not found").
