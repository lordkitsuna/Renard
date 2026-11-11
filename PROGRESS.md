# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- 4c-4b done (feed_items fns); next 4c-4c RSS fetcher module.
- All workspace checks pass, incl. ignored db tests.

## Done
- 4c-4b: feed_store.rs feed-item fns — FeedItemRow/StoredFeedItem, upsert_feed_items (1 tx, ON CONFLICT update + trim channel to newest 50 by uploaded_ms DESC / video_id ASC, >200 InvalidInput), list_feed_video_ids, latest_feed_items (row_number per channel, per_channel clamp 1..=100, ANY($1::text[]), >500 InvalidInput), delete_feed_items_older_than (same guard/shape as metadata sweep); lib.rs re-exports; 9 ignored db tests in feed_items_tests.rs.
- 4c-3c: periodic metadata cache cleanup — cache_sweep.rs (sweep_once silent 0-on-error, spawn_cache_sweep: immediate + every 6 h, MissedTickBehavior::Delay) started in main.rs only when db Some; PERSISTENT_MAX_AGE_SECS aliased pub in extractor (pub(super) not re-exportable); sqlx added as server dev-dep (owner ruling) for raw backdate UPDATEs; 2 unit + 3 ignored db tests.
- 4c-3b: optional Postgres L2 behind CachedExtractor (stream/channel/channel_by_name/playlist): fresh on L1 miss, 7-day stale fallback on Upstream/Throttled, silent swallow; 12 unit + 1 ignored db test.
- 4c-3a: metadata_cache table (service default 'youtube', kind, cache_key, payload jsonb, fetched_at) + get/put/delete/delete_older_than db fns (age in SQL); 7 ignored db tests.
- 4c-2: /x/playlist-prefs routes (GET list, PUT upsert, DELETE idempotent) in crates/api/src/playlist_prefs.rs, camelCase {playlistId,rememberPositions}, local id rule [A-Za-z0-9_-] 1..=128, reuses authenticate/ApiError/no-db guard from history.rs; 3 unit + 1 no-db + 6 ignored route tests.
## Next
- 4c-4c: RSS fetcher module (reqwest GET https://www.youtube.com/feeds/videos.xml?channel_id=<id>, parse with roxmltree into video ids, titles, published times, fixture-based unit tests; roxmltree is a NEW workspace dependency — add to workspace Cargo.toml + db/extractor crate as needed). Then 4c-4d background refresher loop (runs only when db configured, uses claim_due_channels/upsert_feed_items/finish_channel_refresh), 4c-4e read path (/feed and /feed/rss from store, live fallback, unauthenticated feeds unchanged). Known TODO: login rate limiting not implemented.

## Notes / gotchas
- Builders reject `cargo search`/`cargo fetch` (Permission denied) — main agent runs those directly.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml; rustfmt.toml disable_all_formatting.
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String; &String has no impl). crates.io API blocked → sparse index index.crates.io.
