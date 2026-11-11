# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- 4c-4c done (RSS fetcher module); next 4c-4d refresher loop.
- All workspace checks pass, incl. ignored db tests.

## Done
- 4c-4c: feed_rss.rs — roxmltree 0.20 dep; parse_channel_feed (Atom, valid ids, cap 100), feed_url (local id, max 64), fetch_channel_feed (30 s timeout, 2 MiB TooLarge); 14 unit tests (4 vs local listener).
- 4c-4b: feed_items fns in feed_store.rs: upsert_feed_items (1 tx, ON CONFLICT update + trim newest 50, >200 InvalidInput), list_feed_video_ids, latest_feed_items (per-channel rank, clamp 1..=100, >500 InvalidInput), delete_feed_items_older_than; re-exports; 9 ignored db tests.
- 4c-3c: periodic metadata cache cleanup — cache_sweep.rs (sweep_once silent 0-on-error, spawn_cache_sweep: immediate + every 6 h, MissedTickBehavior::Delay) started in main.rs only when db Some; PERSISTENT_MAX_AGE_SECS aliased pub in extractor (pub(super) not re-exportable); sqlx added as server dev-dep (owner ruling) for raw backdate UPDATEs; 2 unit + 3 ignored db tests.
- 4c-3b: optional Postgres L2 behind CachedExtractor (stream/channel/channel_by_name/playlist): fresh on L1 miss, 7-day stale fallback on Upstream/Throttled, silent swallow; 12 unit + 1 ignored db test.
- 4c-3a: metadata_cache table (service default 'youtube', kind, cache_key, payload jsonb, fetched_at) + get/put/delete/delete_older_than db fns (age in SQL); 7 ignored db tests.
## Next
- 4c-4d: refresher loop crates/server/src/feed_refresh.rs — background task claims due channels (feed_store::claim_due_channels), fetches via feed_rss::fetch_channel_feed, upsert_feed_items, finish_channel_refresh; spawn in main when db present. Then 4c-4e read path.

## Notes / gotchas
- Builders reject `cargo search`/`cargo fetch` (Permission denied) — main agent runs those directly.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml; rustfmt.toml disable_all_formatting.
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String; &String has no impl). crates.io API blocked → sparse index index.crates.io.
