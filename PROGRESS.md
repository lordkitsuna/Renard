# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- 4c-4e-1 done (recently_refreshed_channel_ids); next 4c-4e-2 read path.
- All workspace checks pass, incl. ignored db tests.

## Done
- 4c-4e-1: feed_store.rs — recently_refreshed_channel_ids(pool, ids, max_age_secs): channels with a youtube channel_feed_state row refreshed within max_age_secs (age compared in SQL), ASC order, empty/non-positive age -> empty, >500 -> InvalidInput; re-export; 2 ignored db tests.
- 4c-4d-2: feed_refresh_loop.rs — maintain_once (ensure state for subscribed, delete unsubscribed state, 30-day retention prune), refresh_once (claim 50 due, ≤4 concurrent, 60 s per-channel timeout, always finish), spawn_feed_refresh (60 s tick, maintenance every 10th tick) started in main.rs only when db present; 8 ignored db tests.
- 4c-4d-2a: shared_arc.rs — `impl<E: Extractor + Send + Sync + 'static> Extractor for Arc<E>`, all 14 methods pure delegation to (**self); 3 unit tests (delegation counters, Arc clones share one counter, usable as generic E).
- 4c-4c: feed_rss.rs — roxmltree 0.20 dep; parse_channel_feed (Atom, valid ids, cap 100), feed_url (local id, max 64), fetch_channel_feed (30 s timeout, 2 MiB TooLarge); 14 unit tests (4 vs local listener).
- 4c-4b: feed_items fns in feed_store.rs: upsert_feed_items (1 tx, ON CONFLICT update + trim newest 50, >200 InvalidInput), list_feed_video_ids, latest_feed_items (per-channel rank, clamp 1..=100, >500 InvalidInput), delete_feed_items_older_than; re-exports; 9 ignored db tests.
- 4c-3c: periodic metadata cache cleanup — cache_sweep.rs (sweep_once silent 0-on-error, spawn_cache_sweep: immediate + every 6 h, MissedTickBehavior::Delay) started in main.rs only when db Some; PERSISTENT_MAX_AGE_SECS aliased pub in extractor (pub(super) not re-exportable); sqlx added as server dev-dep (owner ruling) for raw backdate UPDATEs; 2 unit + 3 ignored db tests.
## Next
- 4c-4e-2: read path (crates/api feed) — authenticated /feed and /feed/rss serve stored items for channels returned by recently_refreshed_channel_ids (max age 24 h), live fallback for the rest; unauthenticated feeds unchanged. Then rest of Phase 4.

## Notes / gotchas
- Builders reject `cargo search`/`cargo fetch` (Permission denied) — main agent runs those directly.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml.
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String; &String has no impl). crates.io API blocked → sparse index index.crates.io.
