# rustpiped — progress

## Goal
Self-hosted single binary for easy viewing of YouTube and Twitch and tracking of new
releases and live streams; server-rendered web UI + Piped-compatible API (LibreTube).
Decisions: docs/DECISIONS.md. Roadmap: PLAN.md.

## State
- Phases 1–7a–7b + behind-nginx + dead-channels + cleanup-1 + cleanup-2 + sources-1 done; 5 smoke checks still known_broken (smoke-flow stall, .agent-tmp/5kfix-findings.md).
- sources-1 done: crates/sources (Source trait + YouTubeSource) + model::source types; nothing calls it yet.

## Done
- sources-1: crates/sources crate (Source trait, SourceError, YouTubeSource over shared Extractor) + model::source types (Service, Item, ItemKind, ChannelRef, LiveStatus, Playback); 13 unit tests; unused yet
- review-fix: /proxy preflight no longer shadowed; shared HTTP client timeouts (10 s/30 s) + redirect policy (5 hops; proxy: https under allowed domains); `[rate_limit]` validation (zeros and backoff_max < initial rejected)
- dead-channels: deleted channels/playlists → NotFound (deleted playlist 404 not 502); refresher gone_count/gone_since backoff, 24 h at 3+ strikes, reset on success; "Unavailable" badge on subscriptions; playlist RSS links absolute on public URL
- 7b: GET /rss/playlists/{id} → RSS 2.0 feed (rss_playlist_feed in feed_rss.rs, reuses escape_xml); atom+xml type, public s-maxage=600, feed link from public_url_proxy_base, blank id 400, not-found 404. /clips/{id} NOT built (vendored extractor can't resolve clip ids; PLAN Known gaps).
- cleanup-1: RSS playlist link + atom entry link/id absolute on public base; deleted playlist 400 → 404 (extractor playlist path only); /c success Cache-Control public max-age=600; expired-session sweep + 50/user cap on create; player.js var → const/let

## Next
- Sources scaffolding (sources-1) done. Next per owner/PLAN: wire sources into feed/UI, then Twitch (GQL playback, live status, VODs, clips, chat). cleanup part 3 still open (subscriptions.rs ~508).

## Notes / gotchas
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml.
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String).
- Builders run only plain cargo build|check|clippy|test|tree and `cargo fmt --all --check` (no shell operators); `DENIED` = fix the command, not offline. See AGENTS.md.
- Known flake: `net_comment_with_replies_has_replies_page` — rerun once, report, don't touch.
