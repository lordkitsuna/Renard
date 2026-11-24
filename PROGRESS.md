# rustpiped — progress

## Goal
Self-hosted single binary for easy viewing of YouTube and Twitch and tracking of new
releases and live streams; server-rendered web UI + Piped-compatible API (LibreTube).
Decisions: docs/DECISIONS.md. Roadmap: PLAN.md.

## State
api-keys complete (11-23): keys `rpk_…` sha256-hashed in `api_keys`, `Authorization: Key`
accepted wherever tokens are (session-only for key management, logout, account delete),
`/x/api-keys*` + `/ui/settings` section, per-key inbound rate bucket, `apiKeys` extension.
Phases 1–7b, behind-nginx, dead-channels, cleanup-1/2, sources-1/2a/2b1/2b2a/2b2b,
x-hls(+fix) done; 5 smoke checks still known_broken (.agent-tmp/5kfix-findings.md).

## Done
- api-keys: migration api_keys (user FK cascade, key_hash unique, prefix, last_used_at
  throttled 60 s); authenticate() returns AuthSource; per-key governor bucket keyed by
  sha256 of the key (same value as the hash column); /x/api-keys GET/POST/DELETE (cap 20,
  409, 204/404); /ui/settings create + revoke forms; tests: db, api, web, routes, buckets
- (older Done items archived in HISTORY.md)

## Next
- Twitch live playback, then VODs (expiresAt, muted segments), then chat.
- cleanup part 3 still open (subscriptions.rs ~508).

## Notes / gotchas
- /x/feed cursor (opaque, URL-safe): `{discovered_at_micros}.{service}.{video_id}`, malformed → 400.
- Twitch follow invisible to the live poller unless subscriptions.handle is non-empty
  (twitch_follow_channels needs COALESCE(s.handle,'') <> ''); subscribe via handle.
- API keys are never logged and never returned after creation; the rate bucket identity
  is sha256(key), stable and non-secret (same value as the key_hash index).
- sidx layout verified vs real YouTube data; offsets cumulative from indexEnd+1 (first_offset
  already folded in) — never add it again. Details: HISTORY.md 'sidx layout'.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io].
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String).
- Builders run only plain cargo build|check|clippy|test|tree and `cargo fmt --all --check`;
  `DENIED` = fix the command, not offline. See AGENTS.md.
- Known flake: `net_comment_with_replies_has_replies_page` — rerun once, report, don't touch.
