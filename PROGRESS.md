# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- Crates: model, extractor, proxy, api, server exist and work; db and web are stubs.
- proxy complete: videoplayback GET+POST, images, HLS/DASH manifest rewriting, qhash/expire checks.
- server: /healthcheck, /config, /proxy, TOML config, TCP+Unix listen, graceful shutdown.
- api: GET /streams/{videoId} (31 keys) + GET /search, GET /nextpage/search, GET /suggestions, all proxied via `proxy_content_item`.
- extractor: streams, search, search_next, suggestions via rustypipe.
- All workspace tests pass; 13 ignored live tests pass.

## Done
- 3.5: API search/nextpage/search/suggestions routes with proxied thumbnails; `From<ExtractError>` in api_error; extras: 3 pre-existing extractor lint fixes (unused import, match→matches!, `to_item_type(&self)`→`self`) from 3.4b.
- 3.6a: channel inventory (PLAN.md "Inventory: channel (rustypipe 0.11.4)") + channel JSON types in model crate; AGENTS.md "re-run after last edit" line.
- 3.6b: extractor channel methods (channel/channel_by_name/channel_next/channel_tab) + BadTabData (→400 "invalid data"); unit tests in channel_convert.rs, live tests in tests/live_channel.rs.
- 3.6r1: split extractor convert.rs (704) into convert/: mod.rs 18, details.rs 109, items.rs 34, dates.rs 6, piped_streams.rs 99, format.rs 72, tests.rs 388; fn 33 / #[test] 12 and per-binary counts (146) unchanged.
- PLAN.md: decisions of 2026-11-04 recorded
- 3.6r2: split search_convert.rs (420) into search_convert/: mod.rs 16, items.rs 60, next_page.rs 81, results.rs 47, tests.rs 238; fn 25 / #[test] 11 and per-binary counts (146) unchanged.
- 3.6r3: tests-only cuts — channel_convert.rs (324) → channel_convert/: mod.rs 150, tests.rs 173 (fn 18 / #[test] 7); stream_urls.rs (324) → stream_urls/: mod.rs 112, tests.rs 211 (fn 14 / #[test] 6); per-binary counts (146) unchanged.

## Next
- 3.6c channel API routes. Baseline test counts: 146 = 116 unit (api 7, extractor 30, model 3, proxy 59, server 17) + 30 integration.

## Notes / gotchas
- Live search test: crates/server/tests/live_search.rs (ignored, RustyPipeExtractor, temp storage dir like live_streams.rs).
- Builders 1-2 offline this session; builder3 used for all cargo checks (plain commands only; no pipes/redirects).
