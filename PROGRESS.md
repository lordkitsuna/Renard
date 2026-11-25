# rustpiped — progress

## Goal
Self-hosted single binary for easy viewing of YouTube and Twitch and tracking of new
releases and live streams; server-rendered web UI + Piped-compatible API (LibreTube).
Decisions: docs/DECISIONS.md. Roadmap: PLAN.md.

## State
twitch-live-playback complete (11-24): live Twitch channels play through us — GQL
`PlaybackAccessToken` → usher master → our rewritten `/x/hls/twitch/*` playlists and
`/proxy/twitch/*` media (https, `ttvnw.net`/`jtvnw.net` only), page `/ui/tw/{login}`.
Twitch stays out of every Piped response. Phases 1–7b, behind-nginx, dead-channels,
cleanup-1/2, sources-1/2a/2b1/2b2a/2b2b, x-hls(+fix), api-keys done; browser smoke
`net_browser_ui_smoke` green (11-25, all 9 checks).

## Done
- smoke-fix: 5 known_broken smoke checks fixed — ui_smoke.cjs multi-arg evaluate bug,
  player.js Shaka path now saves rp:pos; mini_player window suppresses only Chromium's
  single-use-MSE blob ERR_FILE_NOT_FOUND; wrapper renamed net_browser_ui_smoke
- twitch-live-playback: `playback` (token+usher+variants), `/x/streams/twitch/{login}`,
  `/x/hls/twitch/*` + `/proxy/twitch/*`, `/ui/tw/{login}` Shaka page (quality selector,
  audio-only), live-strip links; route/web/source tests; 1 ignored net test
- (older Done items archived in HISTORY.md)

## Next
- Twitch VODs (`expiresAt`, muted segments), then Twitch chat.
- cleanup part 3 still open (subscriptions.rs ~508).

## Notes / gotchas
- Twitch live: the access token is fetched per request, never cached; both playlist levels
  are `private, no-store`; only https under `ttvnw.net`/`jtvnw.net` is ever fetched — a bad
  `u` parameter is 400, a foreign host inside a fetched playlist fails that playlist (502).
- `/ui/tw/{login}` reads the poller's `twitch_live` row (no game column), so the page shows
  name/title/viewers only; the island loads via `#player-slot` + `data-player-src` (ui.js)
  and mounts itself.
- Twitch follows are invisible to the live poller unless subscriptions.handle is non-empty
  (twitch_follow_channels needs COALESCE(s.handle,'') <> ''); subscribe via handle.
- API keys are never logged nor returned after creation; the rate bucket identity is
  sha256(key) (same value as the key_hash index).
- /x/feed cursor (opaque, URL-safe): `{discovered_at_micros}.{service}.{video_id}`, malformed → 400.
- Older gotchas (sidx layout, vendored rustypipe, sqlx 0.9 dynamic SQL, builder rules, the
  known flake) live in HISTORY.md ("Moved notes") and AGENTS.md.
