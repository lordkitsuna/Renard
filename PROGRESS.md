# rustpiped — progress

## Goal
Self-hosted single binary for easy viewing of YouTube and Twitch and tracking of new
releases and live streams; server-rendered web UI + Piped-compatible API (LibreTube).
Decisions: docs/DECISIONS.md. Roadmap: PLAN.md.

## State
- Phases 1–6 done; 7a done; 5k browser smoke test in place (6 checks known_broken).
- docs overhaul: AGENTS.md v2.1, docs/ split, workspace lints enforced, network tests `net_*`.

## Done
- 7a: Piped compat gaps — /c/{name} JSON, /registered/badge, /opensearch/suggestions, OPTIONS 200 without CORS, /config registrationDisabled follows settings
- 5i-3: lockup items carry real durations (vendored rustypipe patch; 0 negative durations on the six probed endpoints)
- 6.2-sec: forwarded client address trusted only from private/loopback peers
- 5k: headless browser smoke test; fixed ui.js script chain + Shaka polyfill detection; 6 checks known_broken
- docs: AGENTS v2.1, DECISIONS/ARCHITECTURE/inventory split, STYLE lints wired, `net_` test prefix, logout double-delete no longer panics

## Next
- review-fix: /proxy preflight shadowed by the 7a OPTIONS layer; shared HTTP client timeouts + redirect policy limited to allowed hosts; `[rate_limit]` zero values unvalidated (0 max_concurrent hangs every extractor call).
- Then: 5k-fix (6 known_broken browser checks, mobile header overflow), behind-nginx fix (unix-socket peer = trusted proxy; login limiter uses the forwarded client address), 7b (/rss/playlists, /clips), Twitch source design (with the owner).

## Notes / gotchas
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml.
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String).
- Builders reject `cargo search`/`cargo fetch` — run those yourself.
- Known flake: `net_comment_with_replies_has_replies_page` — rerun once, report, don't touch.
