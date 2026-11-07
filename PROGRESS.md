# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- Crates: model, extractor, proxy, api, server exist and work; db and web are stubs.
- proxy complete: videoplayback, images, HLS/DASH manifest rewriting, qhash/expire checks.
- server: /healthcheck, /config, /proxy, TOML config (incl. [cache]/[rate_limit]/[relay]/[limits]), TCP+Unix listen, graceful shutdown.
- api: all public routes (streams, search, channel, playlists, comments, suggestions, sponsors, dearrow, trending) proxied via `proxy_content_item`; inbound per-IP rate limits (429 + Retry-After).
- extractor: streams/search/channel/comments + music search (music_search/music_search_next) via rustypipe; server wraps RustyPipeExtractor in RateLimited (governor) then Cached (moka), both from config.
- relay: SponsorBlock + DeArrow clients (hash-prefix lookups, alea PRNG port, moka caches), wired into api as /sponsors/{videoId} + /dearrow.
- All workspace tests pass; all live (ignored) tests pass.

## Done
- 3.5.1d: /search + /nextpage/search wire music filters (music_search kind; nextpage search_next → BadNextPage → music_search_next fallback); proxied items; 5 route tests + 1 live (aespa music_albums).
- 3.5.1c: music layer — cache wired (music:<filter>:<query> / music:<token>, search TTLs); rate limiter already covered as of 3.5.1b; map_error → extract_error.rs (289 lines); 4 unit tests.
- 3.5.1b: wire music search — Extractor music_search/music_search_next + all implementors; music_search_fetch.rs; music next-page token (cross-reject, BadNextPage); unit ×5 + 3 live (aespa).
- 3.5.1a: MusicSearchKind (model) + 4 pure music search converters (extractor, pub fns, no wiring); 11 unit tests.
- 3.5.1p: vendored rustypipe patch — AlbumItem.playlist_id (OLAK5uy_...) from search album overlay (musicPlayButtonRenderer/playNavigationEndpoint), 2 album-page sites None.

## Next
- Phase 4: 4.1 crates/db — pool + embedded migrations (port the liquibase schema), users table.

## Notes / gotchas
- Builders reject `cargo search`/`cargo fetch` (Permission denied) — main agent runs those directly.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml; rustfmt.toml disable_all_formatting.
