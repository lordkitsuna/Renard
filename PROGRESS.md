# rustpiped — progress

## Goal
Self-hosted single binary for easy viewing of YouTube and Twitch and tracking of new
releases and live streams; server-rendered web UI + Piped-compatible API (LibreTube).
Decisions: docs/DECISIONS.md. Roadmap: PLAN.md.

## State
sources-2b2b complete: Twitch live poller (120 s tick), twitch_live table, live items in
/x/feed, GET /x/live, `live` extension, web "Live now" + LIVE badge. Phases 1–7b,
behind-nginx, dead-channels, cleanup-1/2, sources-1/2a/2b1/2b2a, x-hls(+fix) done;
5 smoke checks still known_broken (.agent-tmp/5kfix-findings.md).

## Done
- sources-2b2b: twitch_live_loop (120 s, keeps last state on error, silent without follows),
  twitch_live migration, one feed item per stream (live-{started_ms}), /x/feed
  kind/live/viewers/startedMs, GET /x/live (viewers DESC), `live` extension, web "Live now" +
  LIVE badge; Piped JSON stays YouTube-only
- sources-2b2a: Twitch follows — POST /x/import/twitch (≤500, batched users query, store-all-
  or-nothing), DELETE /x/subscriptions/{service}/{id}, subscriptions.handle migration,
  x_feed matches (service, channel_id), channels accepts twitch:, Piped JSON stays YouTube-only
- sources-2b1: /x/feed (discovered_at order, cursor, since, channels) + /x/streams/{service}/{id}
  (youtube) + /x/subscriptions; migration 20261121000001; fixes: decode_cursor ×1_000
## Next
- api-keys per PLAN: per-user keys (`Authorization: Key …`), per-key rate-limit bucket.
- Twitch live playback, then VODs (expiresAt, muted segments), then chat.
- cleanup part 3 still open (subscriptions.rs ~508).

## Notes / gotchas
- /x/feed cursor (opaque, URL-safe): `{discovered_at_micros}.{service}.{video_id}`, malformed → 400.
- Twitch follow invisible to the live poller unless subscriptions.handle is non-empty
  (twitch_follow_channels needs COALESCE(s.handle,'') <> ''); subscribe via handle.
- sidx layout verified vs real YouTube data; offsets cumulative from indexEnd+1 (first_offset
  already folded in) — never add it again. Details: HISTORY.md 'sidx layout'.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io].
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String).
- Builders run only plain cargo build|check|clippy|test|tree and `cargo fmt --all --check`;
  `DENIED` = fix the command, not offline. See AGENTS.md.
- Known flake: `net_comment_with_replies_has_replies_page` — rerun once, report, don't touch.
