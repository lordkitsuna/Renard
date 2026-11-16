# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- 5h-1 committed (checks 1-5 all PASS)

## Done
- 5h-1: per-playlist remember toggle (web playlist_prefs.rs POST db→4KiB→origin→session→csrf→id→0/1→set→303; page form; item links &list; watch data-no-history; JS skip; 4+7 tests)
- 5f-4: web watch history POST /ui/history (db→4KiB→origin→session→csrf→id→clamp→enabled; player-history.js 30s/pause/ended/pagehide beacon; 5f-3 touch fix when since absent; 11 route + 3 asset tests)
- 5f-3: feed filters hide watched / new since last visit (migration last_feed_seen_at; db watched_video_ids + feed_seen_at/touch_feed_seen; api web_feed.rs; web feed_filter.rs pure module + toolbar; touch only plain page 1 w/o since, failure ignored silently; 3 pure + 6 ignored route tests)
- 5f-2: unify no-database page on /ui (not_enabled_page in web pages.rs; home/login/feed/feed-more/subscriptions/subscribe/unsubscribe/export/import no-db 404s HTML; 2 tests converted, 3 added)
- 5f-1: mini-player → player-mini.js island (byte-identical cut, own state from rp:player-ready, rpMiniPlayer.clear + rpPlayer.toMini/fromMini registration); player.js 944→845; 4 asset + 1 watch + 2 route tests

## Next
- 5h-2: split player.js (845 lines) into player.js + player-playlist-or-resume.js, pure refactor

## Notes / gotchas
- Builders reject `cargo search`/`cargo fetch` (Permission denied) — main agent runs those directly.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml.
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String; &String has no impl). crates.io API blocked → sparse index index.crates.io.
- Known flake: `comment_with_replies_has_replies_page` — rerun once, report, don't touch.
