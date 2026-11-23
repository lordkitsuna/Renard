# rustpiped — progress

## Goal
Self-hosted single binary for easy viewing of YouTube and Twitch and tracking of new
releases and live streams; server-rendered web UI + Piped-compatible API (LibreTube).
Decisions: docs/DECISIONS.md. Roadmap: PLAN.md.

## State
sources-2b2a complete: Twitch follows (paste import, unfollow), service-correct feed
matching. Phases 1–7a–7b + behind-nginx + dead-channels + cleanup-1/2 + sources-1/2a/2b1 +
x-hls + x-hls-fix done; 5 smoke checks still known_broken (smoke-flow stall,
.agent-tmp/5kfix-findings.md).

## Done
- sources-2b2a: Twitch follows — POST /x/import/twitch (≤500, batched users query, store-all-
  or-nothing), DELETE /x/subscriptions/{service}/{id}, subscriptions.handle migration,
  x_feed matches (service, channel_id), channels accepts twitch:, Piped JSON stays YouTube-only
- sources-2b1: /x/feed (discovered_at order, cursor, since, channels) + /x/streams/{service}/{id} (youtube) + /x/subscriptions; migration 20261121000001; fixes: decode_cursor ×1_000, valid UC ids in tests
- x-hls-fix: audio renditions → /x/hls/{id}/{audio-itag}.m3u8 media playlists (video or AAC audio itag); AUTOSELECT=YES; first_offset counted once (base=index_end+1); +1 unit, net test fetches default audio playlist
## Next
- sources-2b2b per PLAN: Twitch live poller + /x/feed combined view, live pinned first.
  Follows exist (2b2a): rows service='twitch', handle = display name, feed entries
  'twitch:<channel_id>', badge live_twitch. Poller: batched fetch_live(logins) in
  crates/sources/src/twitch.rs, store via XFeed::upsert_items (is_live/viewers/started_at)
  on a refresher-like cadence. cleanup part 3 still open (subscriptions.rs ~508).

## Notes / gotchas
- /x/feed cursor (opaque, URL-safe): `{discovered_at_micros}.{service}.{video_id}`, splitn(3,'.'), malformed → 400 "invalid cursor".
- sidx layout verified vs real YouTube data; offsets cumulative from indexEnd+1 (first_offset already folded in) — never add it again. Details: HISTORY.md 'sidx layout'.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml.
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String).
- Builders run only plain cargo build|check|clippy|test|tree and `cargo fmt --all --check` (no shell operators); `DENIED` = fix the command, not offline. See AGENTS.md.
- Known flake: `net_comment_with_replies_has_replies_page` — rerun once, report, don't touch.
