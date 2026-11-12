# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- Phase-4 review fixes 1-4 done: Takeout CSV export quotes + formula-defuse ('=,+,-,@,tab,CR), quote-aware multi-line CSV import (never panics on unterminated quote), limiter Instant math saturating on backwards clock. All five standard checks pass incl. ignored.

## Done
- 4-review-1: review fixes — csv_field quotes CR + defuses =,+,-,@,tab,CR with ' ; record-based CSV import (quote state across lines, "" escapes, unterminated quote safe) ; login_limit elapsed_since (checked_duration_since) ; 7 unit tests.
- 4d-3b: /x/import/subscriptions + /x/export/subscriptions routes (auto-detect import incl. FreeTube .db; piped/newpipe/freetube/takeout export; override flag; 404 no-db); 12 ignored + 1 route tests.
- 4d-3a: sub_formats.rs — pure import/export: auto-detect plain id list / Piped / NewPipe / FreeTube (JSON or .db) / Takeout CSV; export in 4 formats; ≤2 MB, ≤5000 channels, names ≤200; 20 unit tests.
- 4d-2: login_limit.rs (PeerAddr extractor, public-addr filter, bounded map) wired in accounts.rs login/register; 9 unit + 6 ignored route tests.
- 4c-4e-2: api feed_stored.rs — authenticated /feed + /feed/rss serve stored items of channels refreshed ≤24 h, unserved channels live, full live on db error; unauth + no-db unchanged; 4 unit + 5 ignored route tests.
- 4c-4e-1: feed_store.rs — recently_refreshed_channel_ids(pool, ids, max_age_secs): channels with a youtube channel_feed_state row refreshed within max_age_secs (age compared in SQL), ASC order, empty/non-positive age -> empty, >500 -> InvalidInput; re-export; 2 ignored db tests.
## Next
- Phase 5a (design the cookie-session contract). Review findings 5-7 accepted as is.

## Notes / gotchas
- Builders reject `cargo search`/`cargo fetch` (Permission denied) — main agent runs those directly.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml.
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String; &String has no impl). crates.io API blocked → sparse index index.crates.io.
