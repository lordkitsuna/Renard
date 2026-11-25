# rustpiped — progress

## Goal
Self-hosted single binary for easy viewing of YouTube and Twitch and tracking of new
releases and live streams; server-rendered web UI + Piped-compatible API (LibreTube).
Decisions: docs/DECISIONS.md. Roadmap: PLAN.md.

## State
twitch-vod-1a complete (11-25): the VOD SOURCE LAYER exists in crates/sources —
`TwitchSource::list_vods(login, cursor)` (plain `videos` connection, offset cursor) and
`vod_playback(id)` (persisted VOD token → usher `/vod/{id}.m3u8`; expiresAt = publish +
60 days, muted segments not exposed publicly). No routes/proxy/web yet. Live Twitch
playback, phases 1–7b, x-hls, api-keys, browser smoke all green (see HISTORY.md).

## Done
- twitch-vod-1a: gql extensions + VOD token/list queries + structs; vod.rs list_vods +
  vod_playback; 12 unit + 1 ignored net_twitch_vod tests
- smoke-fix: 5 known_broken smoke checks fixed (see HISTORY.md)
- twitch-live-playback: `playback`, `/x/streams/twitch/{login}`, `/x/hls/twitch/*`,
  `/proxy/twitch/*`, `/ui/tw/{login}` page (see HISTORY.md)
- (older Done items archived in HISTORY.md)

## Next
- twitch-vod-1b: routes `/x/streams/twitch/vod/{id}`, `/x/hls/twitch/vod/{id}.m3u8`,
  `/x/channels/twitch/{login}/videos`; `twitchVods` capability in
  crates/api/src/extensions.rs; proxy allow-list learned from the VOD master (rotating
  CloudFront hosts under ttvnw.net/jtvnw.net); web page + links. Then Twitch chat.
- cleanup part 3 still open (subscriptions.rs ~508).

## Notes / gotchas
- Twitch VODs: the persisted FilterableVideoTower_Videos cursor fails
  IntegrityCheckFailed from non-browser clients (probed) → offset cursor `o<n>`, scan
  cap 100; no muted-segment fields for the web client id;usher VOD master params:
  sig/token/allow_source/allow_audio_only/p.
- Twitch live: token fetched per request, never cached; playlists `private, no-store`;
  only https under `ttvnw.net`/`jtvnw.net` is fetched (bad `u` → 400, foreign host →
  that playlist 502). `/ui/tw/{login}` reads the poller row (no game column).
- Twitch follows invisible to the poller unless subscriptions.handle non-empty.
- API keys never logged/returned after creation; rate bucket identity sha256(key).
- /x/feed cursor (opaque, URL-safe): `{discovered_at_micros}.{service}.{video_id}`,
  malformed → 400.
- Older gotchas (sidx layout, vendored rustypipe, sqlx 0.9, builder rules, flake) in
  HISTORY.md ("Moved notes") and AGENTS.md.
