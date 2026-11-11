# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- 4c-3b done (optional Postgres L2 behind CachedExtractor, stream/channel/channel_by_name/playlist); next 4c-3c cleanup sweep.
- All workspace checks pass, incl. ignored db tests.

## Done
- 4c-3b: optional Postgres L2 behind CachedExtractor (stream/channel/channel_by_name/playlist): fresh on L1 miss, 7-day stale fallback on Upstream/Throttled, silent swallow; 12 unit + 1 ignored db test.
- 4c-3a: metadata_cache table (service default 'youtube', kind, cache_key, payload jsonb, fetched_at) + get/put/delete/delete_older_than db fns (age in SQL); 7 ignored db tests.
- 4c-2: /x/playlist-prefs routes (GET list, PUT upsert, DELETE idempotent) in crates/api/src/playlist_prefs.rs, camelCase {playlistId,rememberPositions}, local id rule [A-Za-z0-9_-] 1..=128, reuses authenticate/ApiError/no-db guard from history.rs; 3 unit + 1 no-db + 6 ignored route tests.
- 4c-1: playlist_prefs table (playlist_id text, service default 'youtube', PK user/service/playlist_id) + list/get/set/delete db fns + delete_playlist removes the own playlist's pref (rows_affected guard); 6 ignored db tests.
- 4b-2-e2: review fixes — page_window saturating_mul (overflow), added_date bound 0..=253402300799000 ms (shared valid_added_date, 400), at_epoch_millis Result/DbError::InvalidInput (no panic), append playlist lock FOR UPDATE; 2 unit + 2 ignored route + 2 ignored db tests.
## Next
- 4c-3c: cleanup sweep (delete_cached_metadata_older_than). 4c-4: RSS feed refresh. Known TODO: login rate limiting not implemented.

## Notes / gotchas
- Builders reject `cargo search`/`cargo fetch` (Permission denied) — main agent runs those directly.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml; rustfmt.toml disable_all_formatting.
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String; &String has no impl). crates.io API blocked → sparse index index.crates.io.
