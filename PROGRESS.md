# rustpiped — progress

## Goal
Self-hosted single binary for easy viewing of YouTube and Twitch and tracking of new
releases and live streams; server-rendered web UI + Piped-compatible API (LibreTube).
Decisions: docs/DECISIONS.md. Roadmap: PLAN.md.

## State
- Phases 1–6 done; 7a done; 5k-fix: mobile_layout passes + auto-start playback; 5 smoke checks still known_broken (smoke-flow playback stall, evidence in .agent-tmp/5kfix-findings.md).
- docs overhaul: AGENTS.md v2.1, docs/ split, workspace lints enforced, network tests `net_*`.
- behind-nginx done: `api::client_addr` shared rule (unix socket / loopback peer = trusted proxy; X-Real-IP else last XFF else peer; unresolvable → one "unknown" bucket); login/register + inbound limits, Secure cookie, origin checks use it; nginx example on the unix socket with image proxy_cache.

## Done
- behind-nginx: one client-address rule (unix/loopback proxy trust, X-Real-IP/XFF resolve) shared by login/register + inbound limits, Secure cookie, origin checks; nginx example uses the socket and caches proxied images
- 5k-fix (part 2): mobile_layout passes (header fits 390 px); player.js auto-start kept; 5 checks remain known_broken (stall in smoke flow; deadline closeout)
- review-fix: /proxy preflight no longer shadowed; shared HTTP client timeouts (10 s/30 s) + redirect policy (5 hops; proxy: https under allowed domains); `[rate_limit]` validation (zeros and backoff_max < initial rejected)

## Next
- 7b (/rss/playlists, /clips), then cleanup, then Twitch source design (with the owner). The 5 known_broken smoke checks (playback stall in smoke flow) can be revisited with a fresh-session budget: probe the smoke browser context for the frozen-currentTime symptom before touching the checks.

## Notes / gotchas
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml.
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String).
- Builders run only plain cargo build|check|clippy|test|tree and fmt --check (no shell operators); `DENIED` = fix the command, not offline. See AGENTS.md.
- Known flake: `net_comment_with_replies_has_replies_page` — rerun once, report, don't touch.
