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

## Next
- 1.1 crates/model types for /streams/{id} per Inventory: API (VideoInfo, Stream, Subtitle, StreamItem), serde camelCase. rustypipe source already decided: crates.io 0.11.4 (workspace dep). Files: crates/model/src/* only.

## Notes / gotchas
- rustc 1.99.1, edition 2024.
- [[bin]] rustpiped needs explicit `path = "src/main.rs"` (package name is `server`).
- sqlx runtime queries only (query_as + FromRow, sqlx::migrate!); no query! macros.
- Old schema: hbm2ddl validate + liquibase changelog in Piped-Backend; port in 4.1.
- No feature code, no DB, no axum/sqlx/rustypipe deps before phase 1 (spike 1.0 may add a rustypipe dep to crates/extractor only, reverted or kept per its outcome).
- Player = shaka-player 5.1.0 + SABR adapter; SABR is new (old Piped has none). piped-proxy: no client-side POST (fixed-body POST upstream only); our proxy adds streamed POST passthrough (2.5).
- rustypipe 0.11.4 API: `RustyPipe::builder().storage_dir(p).build()?` then `.query().player(id)`. Without botguard the client order is Ios, Tv (no PO token); Desktop/DesktopMusic/Mobile need rustypipe-botguard (binary release or cargo install; native, no JS engine at runtime).
- .agent-tmp/rustypipe-main: clone of codeberg main (rev c93bafd8, 2026-08-03) kept for the SABR local-patch sub-step. reqwest pinned 0.12.28 = rustypipe's version. Resolver 3 (edition 2024).
