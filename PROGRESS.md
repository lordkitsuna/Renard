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

## Next
- 3.6: channel + channel tabs + nextpage/channel (PLAN.md 3.6).

## Notes / gotchas
- Live search test: crates/server/tests/live_search.rs (ignored, RustyPipeExtractor, temp storage dir like live_streams.rs).
- Builder1 used for all cargo checks this session.
