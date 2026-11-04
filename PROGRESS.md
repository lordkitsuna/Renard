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
- chore: trimmed PROGRESS.md (Done entries moved to HISTORY.md verbatim); tightened AGENTS.md session rules.
- 3.5: API search/nextpage/search/suggestions routes with proxied thumbnails; `From<ExtractError>` in api_error; extras: 3 pre-existing extractor lint fixes (unused import, match→matches!, `to_item_type(&self)`→`self`) from 3.4b.
- 3.6a: channel inventory (PLAN.md "Inventory: channel (rustypipe 0.11.4)") + channel JSON types in model crate; AGENTS.md "re-run after last edit" line.
- 3.6b: extractor channel methods (channel/channel_by_name/channel_next/channel_tab) + BadTabData (→400 "invalid data"); unit tests in channel_convert.rs, live tests in tests/live_channel.rs.

## Next
- 3.6c: channel API routes (GET /channel/{id}, /user/{name}, /nextpage/channel, channel tab routes) using the new extractor methods; see PLAN.md 3.6.

## Notes / gotchas
- Live search test: crates/server/tests/live_search.rs (ignored, RustyPipeExtractor, temp storage dir like live_streams.rs).
- Builder1 used for all cargo checks this session.
