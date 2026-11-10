# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- 4b-2-b done; next 4b-2-c (v1 watch_history routes).
- All api+server checks pass; new route tests: 1 live + 9 ignored (all pass).

## Done
- 4b-2-b: v1 playlists routes (list/create/get/update/delete, add/remove video, both slash forms); reuses Piped name/desc/video-id validators + db delete_playlist; 5 unit + 1 no-db route test + 9 ignored route tests.
- 4b-2-a2: history_v1.rs (WatchV1; upsert_watch_v1/update_watch_meta_v1/get_watch_v1/list_watch_v1, reuses clamp_position, legacy rows read via COALESCE), 9 ignored db tests; list_playlists_v1 ordering aligned to list_playlists (created_at ASC).
- 4b-2-a1: migration 20261109000004 (v1 sync extensions), playlists_v1.rs (V1Playlist/V1Video, 6 fns reusing remove_playlist_video_at), bookmarks.rs (Bookmark + 4 fns), 9 ignored db tests.
- 4b-1: LibreTube sync API part 1 — /meta, /v1/account/* (register/login/delete), /v1/subscriptions[/], /v1/subscriptions/groups/*; db groups layer; shared account helpers; tests in crates/server/tests/ltsync_routes.rs.
- 4a-3: user playlists — playlists + playlist_videos tables (dense positions, renumber in one tx); 9 /user/playlists routes + /import/playlist (object or array body, bare/youtu.be/watch URLs); public GET /playlists/{uuid} + nextpage (unauth, uploader = owner); add snapshot conc 6/4 s, title falls back to id; 16 unit + 8 route tests (6 ignored).
## Next
- 4b-2-c: v1 watch_history routes (PUT must respect users.history_enabled); then 4b-2-d v1 playlist_bookmarks routes, 4b-2-e docs/checks/review. Known TODO: login rate limiting not implemented.

## Notes / gotchas
- Builders reject `cargo search`/`cargo fetch` (Permission denied) — main agent runs those directly.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml; rustfmt.toml disable_all_formatting.
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String; &String has no impl). crates.io API blocked → sparse index index.crates.io.
