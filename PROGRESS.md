# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- 5f-1 committed

## Done
- 5f-1: mini-player → player-mini.js island (byte-identical cut, own state from rp:player-ready, rpMiniPlayer.clear + rpPlayer.toMini/fromMini registration); player.js 944→845; 4 asset + 1 watch + 2 route tests
- 5e-2: /ui/subscriptions page + CSRF subscribe/unsubscribe forms on channel pages (mutate order db→size→origin→session→csrf→id→core; 7 unit + 4 non-ignored / 7 ignored route tests; .sub-*/.channel-sub CSS)
- 5e-1: /ui/feed (live first, newest, group by channel, load more)
- 5d-5b: persistent mini-player (hx-preserve #mini-player in layout body; toMini/fromMini/clearMini in player.js, beforeSwap + boot-mini in ui.js, mini CSS; login checked signed out); 1 layout + 2 asset + 1 route tests; player.js 944 lines (accepted, split later)
- 5d-5a: hx-boost navigation (body true; login/logout forms false) + ui.js on-demand player loader (shaka/player/player-sb into #player-slot, rpPlayer.init/teardown); tests updated + added

## Next
- 5f-2: unify no-db 404 on /ui/* + feed hide-watched (see Phase 5 backlog)

## Notes / gotchas
- Builders reject `cargo search`/`cargo fetch` (Permission denied) — main agent runs those directly.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml.
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String; &String has no impl). crates.io API blocked → sparse index index.crates.io.
- Known flake: `comment_with_replies_has_replies_page` — rerun once, report, don't touch.
