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
- 3.7d3: inbound per-IP rate limits ([limits] TOML, governor limit middleware in api, ConnectInfo peer IP + trusted XFF, 429+Retry-After, healthcheck/proxy exempt; 7 integration + 3 unit tests)
- 3.7d2: [cache]/[rate_limit]/[relay] TOML sections in server config (flat cache_section.rs etc.; *_secs→Duration in server crate); main.rs wiring; config.example.toml; 12 unit tests (defaults==runtime, overrides, unknown-key).
- 3.7d1: Cache-Control headers on public API routes (api/cache_control.rs middleware, 2xx only) + housekeeping (AGENTS scout rule, PLAN bullet, vendor allow+PATCHES 5); unit + 6 integration tests.
- 3.11a: relay crate (SponsorBlock + DeArrow clients): hash-prefix lookups (sha2 0.10, hex 0.4), alea PRNG (Java port), moka caches, server fall-through; 7 unit + 3 fallback + 2 live tests.
- 3.9b: comment routes (comments + nextpage), api/comments.rs; stub + live tests; Step 0 playlist_convert wiring; vendor avatar fallback patch, 7 vendor src files differ from registry.

## Next
- phase 4 (db + accounts) per PLAN.md.

## Notes / gotchas
- Builders reject `cargo search`/`cargo fetch` (Permission denied) — main agent runs those directly.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml; vendor excluded from workspace; rustfmt.toml disable_all_formatting.
