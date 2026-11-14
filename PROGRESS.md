# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- 5d-5a: hx-boost navigation + on-demand ui.js player loader; all standard
  checks green; committed.

## Done
- 5d-5a: hx-boost navigation (body true; login/logout forms false) + ui.js on-demand player loader (shaka/player/player-sb into #player-slot, rpPlayer.init/teardown); tests updated + added
- 5d-4: SponsorBlock segments + skip controls + chapters — split to player-sb.js asset (rp:player-ready contract, 8 categories auto/manual/off, segbar, settings, chapter links); 4 asset + 3 route tests
- 5d-3: SABR canary live test (live_sabr_canary.rs: 3 stable videos, plain-URL adaptive video + audio w/ valid init/index ranges, max height >= 720, sabr-url still None, 1 retry on network err) + PLAN 5d-3 owner plan record
- 5d-2b: Shaka 5.3.4 vendored (sha256-verified, Apache-2.0 sidecar) + watch-page DASH HD / live HLS with one-attempt native fallback; CSP `media-src 'self' blob: https:`; 3 asset + 1 watch unit + 5 route tests
- 5d-2a-fix: MPD mimeType (allowlist, base-MIME set key), AudioChannelConfiguration before BaseURL, proxy-only URLs; 5 unit + 1 route tests; all checks green
## Next
- 5d-5b: persistent mini-player (needs hx-preserve + back/forward handling;
  separate owner decision — see PLAN.md Player roadmap). Manual browser test
  before starting: search→watch→search→watch, back/forward, login/logout.

## Notes / gotchas
- Builders reject `cargo search`/`cargo fetch` (Permission denied) — main agent runs those directly.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml.
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String; &String has no impl). crates.io API blocked → sparse index index.crates.io.
- Known flake: `comment_with_replies_has_replies_page` — rerun once, report, don't touch.
