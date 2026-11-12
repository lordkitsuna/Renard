# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- 5c-2 done: server-rendered channel page with htmx load-more uploads; all standard checks pass incl. ignored.

## Done
- 5c-2: channel page — /ui/channel/{id} + /more htmx load-more, 400/404/502 friendly pages, live pinned first, escaped/truncated description; 6 unit + 7 no-db route tests
- 5c-1: search page — /ui/search + /ui/search/more htmx load-more, vendored htmx 2.0.4 (?v= hash asset), 502 page / swappable fragment errors, q truncation; 12 web unit + 9 no-db route tests
- 5b: web crate skeleton — maud layout, login + home pages, embedded dark-first CSS (?v= hash caching), safe_href item card; 12 unit + 5 route tests; Topcoat rejected after spike
- 5a: cookie session login for /ui (login, logout, session, CSRF, headers)
- 4d-3a: sub_formats.rs — pure import/export: auto-detect plain id list / Piped / NewPipe / FreeTube (JSON or .db) / Takeout CSV; export in 4 formats; ≤2 MB, ≤5000 channels, names ≤200; 20 unit tests.
## Next
- Phase 5c-3 (video page: player mount + comments).

## Notes / gotchas
- Builders reject `cargo search`/`cargo fetch` (Permission denied) — main agent runs those directly.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml.
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String; &String has no impl). crates.io API blocked → sparse index index.crates.io.
