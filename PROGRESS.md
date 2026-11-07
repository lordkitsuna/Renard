# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- Crates: model, extractor, proxy, api, server exist and work; db and web are stubs.
- proxy complete: videoplayback, images, HLS/DASH manifest rewriting, qhash/expire checks.
- server: /healthcheck, /config, /proxy, TOML config (incl. [cache]/[rate_limit]/[relay]/[limits]), TCP+Unix listen, graceful shutdown.
- api: streams, search(+nextpage), suggestions, channel(+tabs, nextpage), playlists(+nextpage), comments(+nextpage), sponsors, dearrow (thumbnails proxied per call), /trending stub; all proxied via `proxy_content_item`; inbound per-IP rate limits (governor, peer IP / trusted XFF, 429 + Retry-After).
- extractor: streams/search/channel/comments via rustypipe; server wraps `RustyPipeExtractor` in `RateLimitedExtractor` (governor) then `CachedExtractor` (moka), both from config.
- relay: SponsorBlock + DeArrow clients (hash-prefix lookups, alea PRNG port, moka caches), wired into api as /sponsors/{videoId} + /dearrow (RelayConfig → ApiState at startup).
- All workspace tests pass; all live (ignored) tests pass.

## Done
- 3.5.1a: MusicSearchKind (model) + 4 pure music search converters (extractor, pub fns, no wiring); 11 unit tests.
- 3.5.1p: vendored rustypipe patch — AlbumItem.playlist_id (OLAK5uy_...) from search album overlay (musicPlayButtonRenderer/playNavigationEndpoint), 2 album-page sites None.
- 3.12c: cache_section.rs unit tests (3 fns + assert_cache_eq) moved to sibling cache_section_tests.rs via #[path]; no behaviour change.
- 3.12b: shared image-proxy helpers in crates/api/src/proxy_images.rs (10 fns, bodies copied by line range from channel/playlist/comments/search); call sites call crate::proxy_images::*; no behaviour change (215 pass, 30 live pass).
- 3.12a: split app_routes.rs into tests/common/mod.rs + 8 topic route files (29–198 lines); 41 tests moved by line-range copy, no behaviour change (40 + 1 ignored live).

## Next
- 3.5.1b: music search wiring — trait methods music_search/music_search_next + 6 implementors (real one-line delegations, stubs Err(NotFound)), NextPage music_kind token (encode_next 4th param, call sites: comments 2, playlist 2, channel 4, search 1), live tests (per kind "aespa": >=5 items, albums >=half /playlist?list=OLAK5uy_, songs all /watch?v=, songs next page >=1), then API routes; then phase 4.

## Notes / gotchas
- Builders reject `cargo search`/`cargo fetch` (Permission denied) — main agent runs those directly.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml; vendor excluded from workspace; rustfmt.toml disable_all_formatting.
