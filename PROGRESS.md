# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- 5i-1 feed cards live only on evidence + missing playlist is a 404 page committed (checks 1-5 all PASS); live feed 30 cards / 0 LIVE, valid PL 200 / no LIVE, dead PL 502 (extractor Unavailable, out of scope); server left running on 8099

## Done
- 5i-1: feed/channel/search cards live only on positive evidence (stream_kind in card.rs; unknown duration not live) + missing playlist → 404 page & /more fragment (fragment_not_found); 2 unit + 1 ignored + 2 route tests; live 30 cards / 0 LIVE
- 5h-1: per-playlist remember toggle (web playlist_prefs.rs POST db→4KiB→origin→session→csrf→id→0/1→set→303; page form; item links &list; watch data-no-history; JS skip; 4+7 tests)
- 5f-4: web watch history POST /ui/history (db→4KiB→origin→session→csrf→id→clamp→enabled; player-history.js 30s/pause/ended/pagehide beacon; 5f-3 touch fix when since absent; 11 route + 3 asset tests)
- 5f-3: feed filters hide watched / new since last visit (migration last_feed_seen_at; db watched_video_ids + feed_seen_at/touch_feed_seen; api web_feed.rs; web feed_filter.rs pure module + toolbar; touch only plain page 1 w/o since, failure ignored silently; 3 pure + 6 ignored route tests)
- 5f-2: unify no-database page on /ui (not_enabled_page in web pages.rs; home/login/feed/feed-more/subscriptions/subscribe/unsubscribe/export/import no-db 404s HTML; 2 tests converted, 3 added)


## Next
- 5h-2: split player.js (845 lines) into player.js + player-playlist-or-resume.js, pure refactor

## Notes / gotchas
- Builders reject `cargo search`/`cargo fetch` (Permission denied) — main agent runs those directly.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml.
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String; &String has no impl). crates.io API blocked → sparse index index.crates.io.
- Known flake: `comment_with_replies_has_replies_page` — rerun once, report, don't touch.
