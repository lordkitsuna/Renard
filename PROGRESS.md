# rustpiped — progress

## Goal
Self-hosted single binary for easy viewing of YouTube and Twitch and tracking of new
releases and live streams; server-rendered web UI + Piped-compatible API (LibreTube).
Decisions: docs/DECISIONS.md. Roadmap: PLAN.md.

## State
twitch-vod-1b complete (11-26): VOD routes exist — `/x/streams/twitch/vod/{id}` (JSON:
title/channel/lengthSeconds/createdAt/expiresAt/mutedSegments/hls), `/x/hls/twitch/vod/
{id}.m3u8` + variant playlists rewritten to `/proxy/twitchvod/` (qhash-signed,
`*.cloudfront.net` only, media-suffix allow-list, redirects refused), `/x/channels/
twitch/{login}/videos?cursor=`, `twitchVods` capability. No web page yet. Live Twitch
playback, phases 1–7b, x-hls, api-keys, browser smoke all green (see HISTORY.md).

## Done
- twitch-vod-1b: vod routes + twitchvod proxy + `twitchVods` + tests (see HISTORY.md)
- twitch-vod-1a: gql extensions + VOD token/list queries; vod.rs list_vods + vod_playback
- smoke-fix: 5 known_broken smoke checks fixed
- twitch-live-playback: `playback`, `/x/streams/twitch/{login}`, `/x/hls/twitch/*`,
  `/proxy/twitch/*`, `/ui/tw/{login}` page (see HISTORY.md)
- (older Done items archived in HISTORY.md)

## Next
- twitch-vod-2 (web page): `/ui/tw/v/{id}` Shaka VOD player (hls.js/Shaka, expiresAt
  notice from `/x/streams/twitch/vod/{id}`), VOD list on `/ui/tw/{login}` from
  `/x/channels/twitch/{login}/videos`. JS changes ⇒ `node --check` + browser smoke.
- cleanup part 3 still open (subscriptions.rs ~508).

## Notes / gotchas
- Twitch VODs: offset cursor `o<n>`, scan cap 100; usher master params
  sig/token/allow_source/allow_audio_only/p; muted_segments always empty for the web
  client id. expiresAt = createdAt + 60 days (documented assumption).
- VOD proxy security: qhash signs host+path+pairs; only https `*.cloudfront.net`
  subdomains, suffixes .ts/.m3u8/.aac/.mp4/.m4s; redirects never followed
  (ProxyError::RedirectRefused, 400). `twitchVods` is camelCase-pinned in
  extensions tests (like apiKeys/streamsDetail).
- Twitch live: token per request, never cached; playlists `private, no-store`; only
  https `ttvnw.net`/`jtvnw.net`. Throttled upstream = retryable 503 (ApiError::throttled).
- Older gotchas (api-keys handling, sidx layout, vendored rustypipe, sqlx 0.9, builder
  rules, flake) in HISTORY.md ("Moved notes") and AGENTS.md.
- net_sabr_canary (extractor) currently fails: YouTube "Sign in to confirm you're not a
  bot" for one canary video; reran identically.
