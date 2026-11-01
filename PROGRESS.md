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

## Next
- 1.0 spike: rustypipe source. Test in crates/extractor (test or example, no production code): does crates.io 0.11.4 (vs codeberg main git dep) return playable streams today, and does it expose serverAbrStreamingUrl / ustreamerConfig / SABR formats? Outcomes: keep crates.io 0.11.4 / switch to codeberg git dep / local patch. Files it may touch: crates/extractor/Cargo.toml + a test or example under crates/extractor only.

## Notes / gotchas
- rustc 1.99.1, edition 2024.
- [[bin]] rustpiped needs explicit `path = "src/main.rs"` (package name is `server`).
- sqlx runtime queries only (query_as + FromRow, sqlx::migrate!); no query! macros.
- Old schema: hbm2ddl validate + liquibase changelog in Piped-Backend; port in 4.1.
- No feature code, no DB, no axum/sqlx/rustypipe deps before phase 1 (spike 1.0 may add a rustypipe dep to crates/extractor only, reverted or kept per its outcome).
- Player = shaka-player 5.1.0 + SABR adapter; SABR is new (old Piped has none). piped-proxy: no client-side POST (fixed-body POST upstream only); our proxy adds streamed POST passthrough (2.5).
- 4 untracked files (AGENTS.md, STYLE.md, cargo-lints.toml, clippy.toml) added from outside; not staged, left alone.
