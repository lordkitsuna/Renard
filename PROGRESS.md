# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- 4d-3a complete: sub_formats.rs pure import/export module (auto-detect plain id list / Piped / NewPipe / FreeTube / Takeout CSV; export in 4 formats), 20 unit tests.
- All five standard checks pass, incl. 236 ignored tests.

## Done
- 4d-3a: sub_formats.rs — pure import/export: auto-detect plain id list / Piped / NewPipe / FreeTube (JSON or .db) / Takeout CSV; export in 4 formats; ≤2 MB, ≤5000 channels, names ≤200; 20 unit tests.
- 4d-2: login_limit.rs (PeerAddr extractor, public-addr filter, bounded map) wired in accounts.rs login/register; 9 unit + 6 ignored route tests.
- 4c-4e-2: api feed_stored.rs — authenticated /feed + /feed/rss serve stored items of channels refreshed ≤24 h, unserved channels live, full live on db error; unauth + no-db unchanged; 4 unit + 5 ignored route tests.
- 4c-4e-1: feed_store.rs — recently_refreshed_channel_ids(pool, ids, max_age_secs): channels with a youtube channel_feed_state row refreshed within max_age_secs (age compared in SQL), ASC order, empty/non-positive age -> empty, >500 -> InvalidInput; re-export; 2 ignored db tests.
- 4c-4d-2: feed_refresh_loop.rs — maintain_once (ensure state for subscribed, delete unsubscribed state, 30-day retention prune), refresh_once (claim 50 due, ≤4 concurrent, 60 s per-channel timeout, always finish), spawn_feed_refresh (60 s tick, maintenance every 10th tick) started in main.rs only when db present; 8 ignored db tests.
## Next
- 4d-3b routes: POST /x/import/subscriptions (auto-detect, auth, same upsert and override flag as /import) and GET /x/export/subscriptions?format=piped|newpipe|freetube|takeout; then Phase 4 review; then Phase 5 (owner decisions).

## Notes / gotchas
- Builders reject `cargo search`/`cargo fetch` (Permission denied) — main agent runs those directly.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml.
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String; &String has no impl). crates.io API blocked → sparse index index.crates.io.
