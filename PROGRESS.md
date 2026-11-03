# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- Crates: model, extractor, proxy, api, server exist and work; db and web are stubs.
- proxy complete: videoplayback GET+POST, images, HLS/DASH manifest rewriting, qhash/expire checks.
- server: /healthcheck, /config, /proxy, TOML config, TCP+Unix listen, graceful shutdown.
- api: GET /streams/{videoId} with proxied URLs (31 top-level keys); search routes not wired yet.
- extractor: streams, search, search_next, suggestions via rustypipe.
- All workspace tests pass; ignored live tests pass (12).

## Done
- chore: trimmed PROGRESS.md (Done entries moved to HISTORY.md verbatim); tightened AGENTS.md session rules.

## Next
- 3.5: API routes (search + suggestions).
