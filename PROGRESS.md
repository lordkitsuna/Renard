# rustpiped — progress

## Goal
Self-hosted single binary for easy viewing of YouTube and Twitch and tracking of new
releases and live streams; server-rendered web UI + Piped-compatible API (LibreTube).
Decisions: docs/DECISIONS.md. Roadmap: PLAN.md.

## State
- Phases 1–7a–7b + behind-nginx + dead-channels + cleanup-1/2 + sources-1/2a/2b1 + x-hls + x-hls-fix done; 5 smoke checks still known_broken (smoke-flow stall, .agent-tmp/5kfix-findings.md).

## Done
- sources-2b1: /x/feed (discovered_at order, cursor, since, channels) + /x/streams/{service}/{id} (youtube) + /x/subscriptions; migration 20261121000001; fixes: decode_cursor ×1_000, valid UC ids in tests
- x-hls-fix: audio renditions → /x/hls/{id}/{audio-itag}.m3u8 media playlists (video or AAC audio itag); AUTOSELECT=YES; first_offset counted once (base=index_end+1); +1 unit, net test fetches default audio playlist
- x-hls: /x/hls/{id}.m3u8 master (H.264 variants, AAC group, maxHeight, no-H.264→404) + {itag} byte-range media playlists via sidx parser; live→307; 10 unit + 10 route + 1 net tests
- sources-2a: TwitchSource (twitch.rs + twitch/gql.rs): public web GQL `users(logins:)` resolve (login/@handle/URL, 4–25 [a-z0-9_], unknown→NotFound) + live_status batched 100 (type≠live→offline); 429→Throttled; 8 stub-server unit tests + 1 ignored net test
- review-fix: /proxy preflight no longer shadowed; shared HTTP client timeouts (10 s/30 s) + redirect policy (5 hops; proxy: https under allowed domains); `[rate_limit]` validation (zeros and backoff_max < initial rejected)
## Next
- sources-2b2 per PLAN: Twitch follows (paste list), live poller, combined feed with live pinned first. cleanup part 3 still open (subscriptions.rs ~508).

## Notes / gotchas
- /x/feed cursor (opaque, URL-safe): `{discovered_at_micros}.{service}.{video_id}`, splitn(3,'.'), malformed → 400 "invalid cursor".
- sidx layout (authoritative, verified vs real YouTube data): full box = reference_ID u32 (both versions), timescale u32, earliest_presentation_time (v0: u32 / v1: u64), first_offset (v0: u32 / v1: u64), reserved u16 + reference_count u16; 12-byte entries: u32 (bit31 type + 31-bit size), subsegment_duration u32, SAP info u32. Offsets relative to indexEnd+1 (the parser starts the accumulator at first_offset, so it is already folded in), cumulative; media base = index_end+1 only — never add first_offset again.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml.
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String).
- Builders run only plain cargo build|check|clippy|test|tree and `cargo fmt --all --check` (no shell operators); `DENIED` = fix the command, not offline. See AGENTS.md.
- Known flake: `net_comment_with_replies_has_replies_page` — rerun once, report, don't touch.
