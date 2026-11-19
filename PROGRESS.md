# rustpiped — progress

## Goal
Self-hosted single binary for easy viewing of YouTube and Twitch and tracking of new
releases and live streams; server-rendered web UI + Piped-compatible API (LibreTube).
Decisions: docs/DECISIONS.md. Roadmap: PLAN.md.

## State
- Phases 1–7a–7b done; 5k-fix: mobile_layout passes + auto-start playback; 5 smoke checks still known_broken (smoke-flow stall, .agent-tmp/5kfix-findings.md).
- behind-nginx done: `api::client_addr` shared rule (unix socket / loopback peer = trusted proxy); login/register limits, Secure cookie, origin checks use it.

## Done
- behind-nginx: one client-address rule (unix/loopback proxy trust, X-Real-IP/XFF resolve) shared by login/register + inbound limits, Secure cookie, origin checks; nginx example uses the socket and caches proxied images
- 5k-fix (part 2): mobile_layout passes (header fits 390 px); player.js auto-start kept; 5 checks remain known_broken (stall in smoke flow; deadline closeout)
- review-fix: /proxy preflight no longer shadowed; shared HTTP client timeouts (10 s/30 s) + redirect policy (5 hops; proxy: https under allowed domains); `[rate_limit]` validation (zeros and backoff_max < initial rejected)
- 7b: GET /rss/playlists/{id} → RSS 2.0 feed (rss_playlist_feed in feed_rss.rs, reuses escape_xml); atom+xml type, public s-maxage=600, feed link from public_url_proxy_base, blank id 400, not-found 404. /clips/{id} NOT built (vendored extractor can't resolve clip ids; PLAN Known gaps).

## Next
- cleanup (PLAN.md Now: mod.rs with impl, leftover #[allow], poisoned-mutex in login_limit.rs, files far over 300 lines, /c/{name} cache header, deleted playlists 502→404, expired-session sweep + per-user cap), then Sources design (with the owner).

## Notes / gotchas
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml.
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String).
- Builders run only plain cargo build|check|clippy|test|tree and fmt --check (no shell operators); `DENIED` = fix the command, not offline. See AGENTS.md.
- Known flake: `net_comment_with_replies_has_replies_page` — rerun once, report, don't touch.
