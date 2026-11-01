# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## Context
- reference/ holds read-only shallow clones (Piped, Piped-Backend, piped-proxy, documentation); never committed (gitignored).
- API contract is an external swagger: https://raw.githubusercontent.com/TeamPiped/OpenAPI/main/swagger.yaml (11 operations), referenced by reference/documentation.
- Fresh repo, branch main. No fork remote configured yet.

## Plan
1. model + extractor: spike rustypipe source (1.0), then /streams/{id} end to end in a test
2. proxy: videoplayback + images + manifest rewriting
3. server + public API: streams, channel, search, suggestions, playlists, comments, trending, nextpage
4. db + accounts: schema, register/login, subscriptions, feed + background refresh, user playlists
5. web frontend: pages per frontend inventory, then the player
6. import from old Piped DB, packaging (systemd unit, install doc, release build)
7. extras from the feature table (SponsorBlock, DeArrow, RYD, etc.), each its own sub-step

## Done
- 0.1: workspace skeleton + plan (7 crate stubs, PLAN.md inventories, config.example.toml, LICENSE, .gitignore)
- 0.2: plan amended (player/SABR, proxy POST, import/export, account link)
- 1.0 spike: rustypipe source. crates.io 0.11.4 PASS (Ios client, no PO token; ranged GETs 206 on both IDs) → kept. SABR fields (serverAbrStreamingUrl / ustreamerConfig) NOT in 0.11.4 nor codeberg main (rev c93bafd8, 2026-08-03) → local patch is a separate sub-step before 5.x. Files: crates/extractor/examples/stream_check.rs, workspace deps (rustypipe/tokio/reqwest), resolver 3.
- 1.1: crates/model serde types for GET /streams/{videoId}. 7 structs mirroring the backend Java obj classes (Streams 30, PipedStream 20, Subtitle 5, StreamItem 14 incl. ContentItem.url, ChapterSegment 3, PreviewFrames 7, MetaInfo 4). Jackson writes nulls, no naming strategy → plain camelCase, no skip_serializing_if. StreamItem.type → r#type + #[serde(rename)]. 8 tests: exact key sets + round-trip. serde 1.0.229 / serde_json 1.0.154 as workspace deps. No SABR fields yet.

## Next
- 1.2: `Extractor` trait in crates/extractor, one method `streams(&self, video_id) -> Result<model::streams::Streams, ExtractError>`; rustypipe impl mapping `query().player(id)` + `query().details(id)` into it; thiserror `ExtractError`. rustypipe can't fill: relatedStreams, metaInfo, chapters, previewFrames, dislikes, uploaderSubscriberCount, uploaderVerified, lbryId, license, visibility, tags → empty/-1; hls likely None under Ios client (check player.hls_manifest_url); proxyUrl we fill. Verify details() API + field names in rustypipe 0.11.4 docs/source before mapping.

## Notes / gotchas
- rustc 1.99.1, edition 2024.
- [[bin]] rustpiped needs explicit `path = "src/main.rs"` (package name is `server`).
- sqlx runtime queries only (query_as + FromRow, sqlx::migrate!); no query! macros.
- Old schema: hbm2ddl validate + liquibase changelog in Piped-Backend; port in 4.1.
- No feature code, no DB, no axum/sqlx/rustypipe deps before phase 1 (spike 1.0 may add a rustypipe dep to crates/extractor only, reverted or kept per its outcome).
- Player = shaka-player 5.1.0 + SABR adapter; SABR is new (old Piped has none). piped-proxy: no client-side POST (fixed-body POST upstream only); our proxy adds streamed POST passthrough (2.5).
- rustypipe 0.11.4 API: `RustyPipe::builder().storage_dir(p).build()?` then `.query().player(id)`. Without botguard the client order is Ios, Tv (no PO token); Desktop/DesktopMusic/Mobile need rustypipe-botguard (binary release or cargo install; native, no JS engine at runtime).
- .agent-tmp/rustypipe-main: clone of codeberg main (rev c93bafd8, 2026-08-03) kept for the SABR local-patch sub-step. reqwest pinned 0.12.28 = rustypipe's version. Resolver 3 (edition 2024).
