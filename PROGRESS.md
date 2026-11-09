# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- 4a-4 done: watch history (db + 6 /x/history routes + per-user switch). Next: 4b LibreTube sync API.
- All workspace tests pass; all live (ignored) tests pass.

## Done
- 4a-4: watch history — watch_history table (bigint, one row per user+video upsert, position clamped to 0..=duration); 6 routes /x/history GET+POST+DELETE, /x/history/settings GET+PUT, /x/history/{videoId} DELETE; per-user switch (default on, no-op when off); pure unit tests + no-db 404 + 6 ignored DB route tests + ignored db round trip; all checks green.
- 4a-3: user playlists — playlists + playlist_videos tables (dense positions, renumber in one tx); 9 /user/playlists routes + /import/playlist (object or array body, bare/youtu.be/watch URLs); public GET /playlists/{uuid} + nextpage (unauth, uploader = owner); add snapshot conc 6/4 s, title falls back to id; 16 unit + 8 route tests (6 ignored).
- 4a-2: feed routes — /feed, /feed/rss + unauth json/rss (GET list or POST); moka 15 min cache per channel, conc 6, 4 s timeout; Cache-Control private/s-maxage=120; hand-built Atom + escaping; 17 tests (4 ignored).
- 4a-1: subscriptions — db table + 7 routes (auth 404 w/o db, caps 10000/500) + lazy resolver (conc 4, 3 s, id fallback), name sort; shared test helper common/accounts.rs; 15 route tests (10 ignored).
- 4.3d: account route errors carry the readable text in both error and message — ApiError.user_facing builder; legacy JSON unit test + plain no-db route test + both-field assertions on 2 ignored tests.
## Next
- 4b: LibreTube sync API per the PLAN.md section; re-read that section before starting.

## Notes / gotchas
- Builders reject `cargo search`/`cargo fetch` (Permission denied) — main agent runs those directly.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml; rustfmt.toml disable_all_formatting.
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String; &String has no impl). crates.io API blocked → sparse index index.crates.io.
