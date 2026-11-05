# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- Crates: model, extractor, proxy, api, server exist and work; db and web are stubs.
- proxy complete: videoplayback GET+POST, images, HLS/DASH manifest rewriting, qhash/expire checks.
- server: /healthcheck, /config, /proxy, TOML config, TCP+Unix listen, graceful shutdown.
- api: /streams, /search, /nextpage/search, /suggestions, /channel/{id}, /user/{name}, /@/{handle}, /nextpage/channel, /channels/tabs; all proxied via `proxy_content_item`.
- extractor: streams, search, search_next, suggestions, channel methods via rustypipe.
- All non-ignored workspace tests pass; the 2 known-broken live checks are parked (PLAN.md Known issues).

## Done
- 3.6d: park known-broken playlists-tab live checks (2 tests `known_broken`, standard checks skip them); PLAN.md "Known issues".
- 3.5: API search/nextpage/suggestions routes, proxied thumbnails; `From<ExtractError>` in api_error.
- 3.6a: channel inventory (PLAN.md "Inventory: channel") + channel JSON types (model); AGENTS.md "re-run after last edit" line.
- 3.6b: extractor channel methods + BadTabData (→400 "invalid data"); unit tests channel_convert.rs, live tests live_channel.rs.
- 3.6r1: split convert.rs (704) into convert/ (7 files, tests.rs 388); fn 33 / #[test] 12, per-binary counts (146) unchanged.
- PLAN.md: decisions of 2026-11-04 recorded
- 3.6r2: split search_convert.rs (420) into search_convert/; fn 25 / #[test] 11, per-binary counts (146) unchanged.
- 3.6r3: tests-only cuts: channel_convert/ (150+173, fn 18 / #[test] 7), stream_urls/ (112+211, fn 14 / #[test] 6); counts (146) unchanged.
- 3.6c: api channel routes + id/nextpage/data validation; stub tests in app_routes.rs, live test server/tests/live_channel.rs; restored extractor live_channel.rs assertions; PLAN.md renumbered 3.7+.

## Next
- 3.7 caching + rate-limit decorators (PLAN.md; see # Decisions (2026-11-04) -> YouTube politeness).

## Notes / gotchas
- Live search test: crates/server/tests/live_search.rs (ignored, RustyPipeExtractor, temp storage dir like live_streams.rs).
- Builders 1-2 offline; builder3 used for cargo checks.
- Parked known_broken tests (PLAN.md Known issues): extractor `channel_playlists_tab_known_broken_lists_playlists`, server `live_channel_playlists_tab_known_broken_is_proxied`; standard checks skip them.
