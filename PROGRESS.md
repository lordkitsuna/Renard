# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- Crates: model, extractor, proxy, api, server exist and work; db and web are stubs.
- proxy complete: videoplayback, images, HLS/DASH manifest rewriting, qhash/expire checks.
- server: /healthcheck, /config, /proxy, TOML config, TCP+Unix listen, graceful shutdown.
- api: streams, search(+nextpage), suggestions, channel(+tabs, nextpage), playlists(+nextpage); all proxied via `proxy_content_item`.
- extractor: streams/search/channel/comments via rustypipe; server wraps `RustyPipeExtractor` in `RateLimitedExtractor` (governor) then `CachedExtractor` (moka).
- All workspace tests pass; ALL live (ignored) tests pass incl. comments (3.9a).

## Done
- 3.9a: `Comment`/`CommentsPage` model + extractor comments/comments_next (comments_convert, cache+rate layers); 6 unit + 3 live tests (dQw4w9WgXcQ).
- 3.8b: playlist routes GET /playlists/{id} + GET /nextpage/playlists/{id} (UUID ids → 404); api/playlist.rs; stub + live tests; images proxied.
- 3.8p: vendor rustypipe 0.11.4 + patch (playlist fallback, playlists-tab rename, continuationItemViewModel token); live tests un-parked and pass; playlist test data → PLbZIPy20-1pN7mqjckepWF78ndb6ci_qi.
- 3.7b: rate-limit + circuit-breaker layer (governor 0.10.4): `RateLimitedExtractor` (rate+burst, `Semaphore` cap, breaker doubles backoff capped at max); `Throttled` → 503 "throttled".
- 3.7c: stale-if-error: per-method stale moka caches (`stale.rs` `fetch_or_stale`), `*_stale_ttl` on `CacheConfig` (streams 5h30m, others 24h); caches built in `cache_build.rs`.
- 3.8a: `Playlist` model + extractor playlist/playlist_next (playlist_convert, cache+rate layers); `ChannelPage`→`StreamsPage` rename; all 3 playlist live tests parked known_broken (rustypipe upstream).

## Next
- 3.9b: comment routes (GET /comments/{videoId} + GET /nextpage/comments/{videoId}) — api + server + stub + live tests.

## Notes / gotchas
- Live search test: crates/server/tests/live_search.rs (ignored, RustyPipeExtractor, temp storage dir like live_streams.rs).
- Builders reject `cargo search`/`cargo fetch` (Permission denied) — main agent runs those directly.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml; vendor excluded from workspace; rustfmt.toml disable_all_formatting.
