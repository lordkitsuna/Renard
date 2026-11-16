# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- 5j-1 done and committed; next is 5j-2

## Done
- 5j-1: /config extensions key (10 kebab names, last field; api/extensions.rs single source: extension_names(has_db,ryd)+state wrapper; 4 db groups only with db, ryd config-gated; json_fields_match_piped +new key; 2 unit + 3 route (1 ignored) tests; smoke 8098/8099 arrays match)
- 5i-3: lockup items carry real durations (vendor patch: badges array + live/upcoming positive evidence; 9 unit + 3 ignored live tests; re-probe 0 negatives on all six endpoints; step 7 no-op)
- 5i-1: feed/channel/search cards live only on positive evidence (stream_kind in card.rs; unknown duration not live) + missing playlist → 404 page & /more fragment (fragment_not_found); 2 unit + 1 ignored + 2 route tests; live 30 cards / 0 LIVE
- 5h-1: per-playlist remember toggle (web playlist_prefs.rs POST db→4KiB→origin→session→csrf→id→0/1→set→303; page form; item links &list; watch data-no-history; JS skip; 4+7 tests)
- 5f-4: web watch history POST /ui/history (db→4KiB→origin→session→csrf→id→clamp→enabled; player-history.js 30s/pause/ended/pagehide beacon; 5f-3 touch fix when since absent; 11 route + 3 asset tests)
- 5i-2: probe duration -1 on running binary (channel 30/30, feed 30/30, playlist 102/102, relatedStreams 20/20, search 0/19, /streams top-level ok) + root cause (lockup length badge only, no fallback, None→-1); web pinning fix blocked on STOP-AND-LIST conflict (no code/test edits, no commit)

## Next
- 5j-2: YouTube-style URLs; 5h-2: player.js split; then 6.4, 6.2, 6.3

## Notes / gotchas
- Builders reject `cargo search`/`cargo fetch` (Permission denied) — main agent runs those directly.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml.
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String; &String has no impl). crates.io API blocked → sparse index index.crates.io.
- Known flake: `comment_with_replies_has_replies_page` — rerun once, report, don't touch.
