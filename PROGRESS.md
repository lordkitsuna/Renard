# rustpiped — progress

## Goal
Self-hosted single binary for easy viewing of YouTube and Twitch and tracking of new
releases and live streams; server-rendered web UI + Piped-compatible API (LibreTube).
Decisions: docs/DECISIONS.md. Roadmap: PLAN.md.

## State
- Phases 1–7a–7b + behind-nginx + dead-channels + cleanup-1 + cleanup-2 + sources-1 + sources-2a done; 5 smoke checks still known_broken (smoke-flow stall, .agent-tmp/5kfix-findings.md).

## Done
- sources-2a: TwitchSource (twitch.rs + twitch/gql.rs): public web GQL `users(logins:)` resolve (login/@handle/URL, 4–25 [a-z0-9_], unknown→NotFound) + live_status batched 100 (type≠live→offline); 429→Throttled; 8 stub-server unit tests + 1 ignored net test
- sources-1: crates/sources crate (Source trait, SourceError, YouTubeSource over shared Extractor) + model::source types (Service, Item, ItemKind, ChannelRef, LiveStatus, Playback); 13 unit tests; unused yet
- review-fix: /proxy preflight no longer shadowed; shared HTTP client timeouts (10 s/30 s) + redirect policy (5 hops; proxy: https under allowed domains); `[rate_limit]` validation (zeros and backoff_max < initial rejected)
- dead-channels: deleted channels/playlists → NotFound (deleted playlist 404 not 502); refresher gone_count/gone_since backoff, 24 h at 3+ strikes, reset on success; "Unavailable" badge on subscriptions; playlist RSS links absolute on public URL
- 7b: GET /rss/playlists/{id} → RSS 2.0 feed (rss_playlist_feed in feed_rss.rs, reuses escape_xml); atom+xml type, public s-maxage=600, feed link from public_url_proxy_base, blank id 400, not-found 404. /clips/{id} NOT built (vendored extractor can't resolve clip ids; PLAN Known gaps).

## Next
- sources-2a done. Next (sources-2b per PLAN): Twitch playback in crates/sources/src/twitch.rs (GQL token → proxied HLS); then wire sources into feed/UI (live status in combined feed). cleanup part 3 still open (subscriptions.rs ~508).

## Notes / gotchas
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml.
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String).
- Builders run only plain cargo build|check|clippy|test|tree and `cargo fmt --all --check` (no shell operators); `DENIED` = fix the command, not offline. See AGENTS.md.
- Known flake: `net_comment_with_replies_has_replies_page` — rerun once, report, don't touch.
