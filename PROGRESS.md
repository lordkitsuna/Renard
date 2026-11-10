# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- 4b-2-e1 done; next 4b-2-e2 (chunked review of the 4b-2 non-test files).
- All workspace checks pass (see builder report); new ignored route tests pass.

## Done
- 4b-2-e1: shared LtChannel type (subscriptions.rs), v1 video field caps (title 1000/thumb 2048/name 200/id 64) on playlist append + history PUT, 3 unit + 2 ignored route tests, PLAN.md 4b-2 section.
- 4b-2-d: v1 playlist_bookmarks routes (list/get/upsert/delete, both slash forms, no-db 404); local valid_public_playlist_id + playlist name/desc validators; 1 no-db + 8 ignored route tests.
- 4b-2-c: v1 watch_history routes (PUT upsert respects history switch, PATCH/GET/DELETE {videoId}, GET list page/state, DELETE all); reuses Lt* types + valid_video_ids from playlists.rs; 7 unit + 1 live + 11 ignored route tests.
- 4b-2-b: v1 playlists routes (list/create/get/update/delete, add/remove video, both slash forms); reuses Piped name/desc/video-id validators + db delete_playlist; 5 unit + 1 no-db route test + 9 ignored route tests.
- 4b-2-a2: history_v1.rs (WatchV1; upsert_watch_v1/update_watch_meta_v1/get_watch_v1/list_watch_v1, reuses clamp_position, legacy rows read via COALESCE), 9 ignored db tests; list_playlists_v1 ordering aligned to list_playlists (created_at ASC).
## Next
- 4b-2-e2: chunked review of crates/db/src/playlists_v1.rs, history_v1.rs, bookmarks.rs; crates/api/src/ltsync/playlists.rs, watch_history.rs, bookmarks.rs (non-test); then 4c (playlist_prefs + /x/playlist-prefs, durable metadata cache). Known TODO: login rate limiting not implemented.

## Notes / gotchas
- Builders reject `cargo search`/`cargo fetch` (Permission denied) — main agent runs those directly.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml; rustfmt.toml disable_all_formatting.
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String; &String has no impl). crates.io API blocked → sparse index index.crates.io.
