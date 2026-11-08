# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- Phase 3 complete: all public API routes live (streams, search, channel, playlists, comments, suggestions, sponsors, dearrow, trending); cache + rate-limit + backoff decorators; SponsorBlock/DeArrow/RYD relays. db and web are stubs.
- All workspace tests pass; all live (ignored) tests pass.

## Done
- 3.14a: split extractor test files over 300 lines into directory modules: rate_limited_extractor/tests/{mod,circuit,limiter,misc,music}.rs (6 tests) and cached_extractor/tests/{mod,coalescing,hit_miss,misc,music,negative_cache,stale,ttl_expiry}.rs (12 tests); git mv + line-range cuts, `use super::*;` per topic file; no behaviour change.
- 3.13a: RYD relay in /streams: RydClient GET {ryd_url}/votes?videoId=, dislikes=likes*(5-rating)/(rating-1) when dislikes<0 && likes>=0; [relay] ryd_url/enabled/timeout_ms; unit 6 + client 4 + route 4 + live 1.
- 3.5.1c: music layer — cache wired (music:<filter>:<query> / music:<token>, search TTLs); rate limiter already covered as of 3.5.1b; map_error → extract_error.rs (289 lines); 4 unit tests.
- 3.5.1b: wire music search — Extractor music_search/music_search_next + all implementors; music_search_fetch.rs; music next-page token (cross-reject, BadNextPage); unit ×5 + 3 live (aespa).
- 3.5.1a: MusicSearchKind (model) + 4 pure music search converters (extractor, pub fns, no wiring); 11 unit tests.

## Next
- Phase 4: 4.1 crates/db — pool + embedded migrations (port the liquibase schema), users table.

## Notes / gotchas
- Builders reject `cargo search`/`cargo fetch` (Permission denied) — main agent runs those directly.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml; rustfmt.toml disable_all_formatting.
