# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- Crates: model, extractor, proxy, api, server exist and work; db and web are stubs.
- proxy complete: videoplayback, images, HLS/DASH manifest rewriting, qhash/expire checks.
- server: /healthcheck, /config, /proxy, TOML config, TCP+Unix listen, graceful shutdown.
- api: streams, search(+nextpage), suggestions, channel(+tabs, nextpage), playlists(+nextpage), comments(+nextpage), sponsors, dearrow (thumbnails proxied per call), /trending stub; all proxied via `proxy_content_item`.
- extractor: streams/search/channel/comments via rustypipe; server wraps `RustyPipeExtractor` in `RateLimitedExtractor` (governor) then `CachedExtractor` (moka).
- relay: SponsorBlock + DeArrow clients (hash-prefix privacy lookups, alea PRNG port, moka caches), wired into the api as /sponsors/{videoId} + /dearrow (RelayConfig → ApiState at startup).
- All workspace tests pass; ALL live (ignored) tests pass incl. comments (3.9a) and relay live lookups (3.11a).

## Done
- 3.7d1: Cache-Control headers on public API routes (api/cache_control.rs middleware, 2xx only, one mapping fn) + housekeeping (AGENTS scout rule, PLAN decision bullet, vendor #![allow(warnings)] + PATCHES entry 5); unit tests + 6 integration tests (config/trending/playlists/comments/sponsors 2xx + invalid id 400).
- 3.11a: relay crate (SponsorBlock + DeArrow clients): hash-prefix lookups (sha2 0.10, hex 0.4), alea PRNG (Java port), moka caches, server fall-through; 7 unit + 3 fallback + 2 live tests.
- 3.9b: comment routes (comments + nextpage), api/comments.rs; stub + live tests; Step 0 playlist_convert wiring; vendor avatar fallback patch (avatarThumbnailUrl), 7 vendor src files differ from registry.
- 3.9a: `Comment`/`CommentsPage` model + extractor comments/comments_next (comments_convert, cache+rate layers); 6 unit + 3 live tests (dQw4w9WgXcQ).
- 3.8b: playlist routes GET /playlists/{id} + GET /nextpage/playlists/{id} (UUID ids → 404); api/playlist.rs; stub + live tests; images proxied.

## Next
- 3.7d (later): remaining YouTube politeness (inbound per-IP limits, `[limits]`/`[cache]` config sections), or start phase 4 (db + accounts) per PLAN.md.

## Notes / gotchas
- Live search test: crates/server/tests/live_search.rs (ignored, RustyPipeExtractor, temp storage dir like live_streams.rs).
- Builders reject `cargo search`/`cargo fetch` (Permission denied) — main agent runs those directly.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml; vendor excluded from workspace; rustfmt.toml disable_all_formatting.
