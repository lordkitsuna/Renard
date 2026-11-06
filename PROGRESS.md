# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- Crates: model, extractor, proxy, api, server exist and work; db and web are stubs.
- proxy complete: videoplayback, images, HLS/DASH manifest rewriting, qhash/expire checks.
- server: /healthcheck, /config, /proxy, TOML config, TCP+Unix listen, graceful shutdown.
- api: streams, search(+nextpage), suggestions, channel(+tabs, nextpage); all proxied via `proxy_content_item`.
- extractor: streams/search/channel via rustypipe; server wraps `RustyPipeExtractor` in `RateLimitedExtractor` (governor) then `CachedExtractor` (moka).
- All non-ignored workspace tests pass; known-broken live checks (channel playlists tab, playlist) parked (PLAN.md Known issues).

## Done
- 3.7a: in-memory caching layer (`CachedExtractor`, moka 0.12.16; per-method TTLs, coalescing, errors not cached); `ExtractError: Clone` (Upstream→Arc); tokio "time" feature for extractor.
- 3.6c: api channel routes + id/nextpage/data validation; stub tests in app_routes.rs, live test server/tests/live_channel.rs; restored extractor live_channel.rs assertions; PLAN.md renumbered 3.7+.
- 3.7b: rate-limit + circuit-breaker layer (governor 0.10.4): `RateLimitedExtractor` (rate+burst, `Semaphore` cap, breaker doubles backoff capped at max); `Throttled` → 503 "throttled".
- 3.7c: stale-if-error: per-method stale moka caches (`stale.rs` `fetch_or_stale`), `*_stale_ttl` on `CacheConfig` (streams 5h30m, others 24h); caches built in `cache_build.rs`.
- 3.8a: `Playlist` model + extractor playlist/playlist_next (playlist_convert, cache+rate layers); `ChannelPage`→`StreamsPage` rename; all 3 playlist live tests parked known_broken (rustypipe upstream).

## Next
- 3.8b API routes: GET /playlists/{id}, GET /nextpage/playlists/{id} (PLAN.md).

## Notes / gotchas
- Live search test: crates/server/tests/live_search.rs (ignored, RustyPipeExtractor, temp storage dir like live_streams.rs).
- Builders reject `cargo search`/`cargo fetch` (Permission denied) — main agent runs those directly.
- Parked known_broken tests (PLAN.md Known issues): extractor `channel_playlists_tab_known_broken_lists_playlists`, server `live_channel_playlists_tab_known_broken_is_proxied`; standard checks skip them.
