# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- 4c-4a done (feed_store tables + channel refresh-state fns); next 4c-4b feed_items fns.
- All workspace checks pass, incl. ignored db tests.

## Done
- 4c-4a: migration 20261110000003_feed_store.sql (channel_feed_state + feed_items, service default 'youtube', bigint ms epochs) + feed_store.rs state fns (list_subscribed_channel_ids, ensure_channel_feed_state spread first refresh, claim_due_channels 10-min lease SKIP LOCKED, finish_channel_refresh SQL interval rule == next_interval_secs + 20% jitter, delete_unsubscribed_feed_state); pure next_interval_secs (min 900 / max 21600 / initial 1800); 3 unit + 9 ignored db tests.
- 4c-3c: periodic metadata cache cleanup — cache_sweep.rs (sweep_once silent 0-on-error, spawn_cache_sweep: immediate + every 6 h, MissedTickBehavior::Delay) started in main.rs only when db Some; PERSISTENT_MAX_AGE_SECS aliased pub in extractor (pub(super) not re-exportable); sqlx added as server dev-dep (owner ruling) for raw backdate UPDATEs; 2 unit + 3 ignored db tests.
- 4c-3b: optional Postgres L2 behind CachedExtractor (stream/channel/channel_by_name/playlist): fresh on L1 miss, 7-day stale fallback on Upstream/Throttled, silent swallow; 12 unit + 1 ignored db test.
- 4c-3a: metadata_cache table (service default 'youtube', kind, cache_key, payload jsonb, fetched_at) + get/put/delete/delete_older_than db fns (age in SQL); 7 ignored db tests.
- 4c-2: /x/playlist-prefs routes (GET list, PUT upsert, DELETE idempotent) in crates/api/src/playlist_prefs.rs, camelCase {playlistId,rememberPositions}, local id rule [A-Za-z0-9_-] 1..=128, reuses authenticate/ApiError/no-db guard from history.rs; 3 unit + 1 no-db + 6 ignored route tests.
## Next
- 4c-4b: feed_items db fns (upsert_feed_items, list_feed_video_ids, latest_feed_items, delete_feed_items_older_than 30 d by fetched_at). Then 4c-4c RSS fetcher (roxmltree, reqwest), 4c-4d background refresher loop (runs only when db configured), 4c-4e read path (/feed and /feed/rss from store, live fallback, unauthenticated feeds unchanged). Known TODO: login rate limiting not implemented.

## Notes / gotchas
- Builders reject `cargo search`/`cargo fetch` (Permission denied) — main agent runs those directly.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml; rustfmt.toml disable_all_formatting.
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String; &String has no impl). crates.io API blocked → sparse index index.crates.io.
