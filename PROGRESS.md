# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- 4b-2-d done; next 4b-2-e (docs + full checks + review).
- All workspace checks pass; ltsync_bookmarks_routes: 1 live + 8 ignored (all pass).

## Done
- 4b-2-d: v1 playlist_bookmarks routes (list/get/upsert/delete, both slash forms, no-db 404); local valid_public_playlist_id + playlist name/desc validators; 1 no-db + 8 ignored route tests.
- 4b-2-c: v1 watch_history routes (PUT upsert respects history switch, PATCH/GET/DELETE {videoId}, GET list page/state, DELETE all); reuses Lt* types + valid_video_ids from playlists.rs; 7 unit + 1 live + 11 ignored route tests.
- 4b-2-b: v1 playlists routes (list/create/get/update/delete, add/remove video, both slash forms); reuses Piped name/desc/video-id validators + db delete_playlist; 5 unit + 1 no-db route test + 9 ignored route tests.
- 4b-2-a2: history_v1.rs (WatchV1; upsert_watch_v1/update_watch_meta_v1/get_watch_v1/list_watch_v1, reuses clamp_position, legacy rows read via COALESCE), 9 ignored db tests; list_playlists_v1 ordering aligned to list_playlists (created_at ASC).
- 4b-2-a1: migration 20261109000004 (v1 sync extensions), playlists_v1.rs (V1Playlist/V1Video, 6 fns reusing remove_playlist_video_at), bookmarks.rs (Bookmark + 4 fns), 9 ignored db tests.
## Next
- 4b-2-e: docs — PLAN.md 4b-2 section + subscription-route wording; full standard checks; chunked review of the new non-test files of 4b-2 (attention: unbounded string input on thumbnail_url / uploader fields in the v1 playlists and watch-history routes). Known TODO: login rate limiting not implemented.

## Notes / gotchas
- Builders reject `cargo search`/`cargo fetch` (Permission denied) — main agent runs those directly.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml; rustfmt.toml disable_all_formatting.
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String; &String has no impl). crates.io API blocked → sparse index index.crates.io.
