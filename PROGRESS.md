# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- 4b-2-e2 done (review fixes); next 4c (playlist_prefs + /x/playlist-prefs, durable metadata cache).
- All workspace checks pass; new unit + ignored route + ignored db tests pass.

## Done
- 4b-2-e2: review fixes — page_window saturating_mul (overflow), added_date bound 0..=253402300799000 ms (shared valid_added_date, 400), at_epoch_millis Result/DbError::InvalidInput (no panic), append playlist lock FOR UPDATE; 2 unit + 2 ignored route + 2 ignored db tests.
- 4b-2-e1: shared LtChannel type (subscriptions.rs), v1 video field caps (title 1000/thumb 2048/name 200/id 64) on playlist append + history PUT, 3 unit + 2 ignored route tests, PLAN.md 4b-2 section.
- 4b-2-d: v1 playlist_bookmarks routes (list/get/upsert/delete, both slash forms, no-db 404); local valid_public_playlist_id + playlist name/desc validators; 1 no-db + 8 ignored route tests.
- 4b-2-c: v1 watch_history routes (PUT upsert respects history switch, PATCH/GET/DELETE {videoId}, GET list page/state, DELETE all); reuses Lt* types + valid_video_ids from playlists.rs; 7 unit + 1 live + 11 ignored route tests.
- 4b-2-b: v1 playlists routes (list/create/get/update/delete, add/remove video, both slash forms); reuses Piped name/desc/video-id validators + db delete_playlist; 5 unit + 1 no-db route test + 9 ignored route tests.
## Next
- 4c: playlist_prefs + /x/playlist-prefs, durable metadata cache. Known TODO: login rate limiting not implemented.

## Notes / gotchas
- Builders reject `cargo search`/`cargo fetch` (Permission denied) — main agent runs those directly.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml; rustfmt.toml disable_all_formatting.
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String; &String has no impl). crates.io API blocked → sparse index index.crates.io.
