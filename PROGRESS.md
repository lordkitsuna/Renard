# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- auth core (4.2) complete: crates/auth pure functions (argon2id hash/verify/dummy, tokens, validation); 16 unit tests ok. Auth routes/config next (4.3).
- All workspace tests pass; all live (ignored) tests pass (37 ok).

## Done
- 4.2: crates/auth — argon2id hash/verify (OnceLock dummy hash), 32-byte hex session tokens + sha256, username/password validators; 16 unit tests ok.
- 4.1: crates/db — sqlx 0.9 runtime pool, embedded migration (users/sessions), users+sessions repos, TestDb throwaway schema (.agent-db-url); 11 ignored db tests ok.
- 3.14a: split extractor test files over 300 lines into directory modules: rate_limited_extractor/tests/{mod,circuit,limiter,misc,music}.rs (6 tests) and cached_extractor/tests/{mod,coalescing,hit_miss,misc,music,negative_cache,stale,ttl_expiry}.rs (12 tests); git mv + line-range cuts, `use super::*;` per topic file; no behaviour change.
- 3.13a: RYD relay in /streams: RydClient GET {ryd_url}/votes?videoId=, dislikes=likes*(5-rating)/(rating-1) when dislikes<0 && likes>=0; [relay] ryd_url/enabled/timeout_ms; unit 6 + client 4 + route 4 + live 1.
- 3.5.1c: music layer — cache wired (music:<filter>:<query> / music:<token>, search TTLs); rate limiter already covered as of 3.5.1b; map_error → extract_error.rs (289 lines); 4 unit tests.

## Next
- 4.3: config flag + auth routes (register/login with auth::validate_*, spawn_blocking hash, dummy_verify for unknown users) + setup step + bearer extractor (sessions.token_hash lookup).

## Notes / gotchas
- Builders reject `cargo search`/`cargo fetch` (Permission denied) — main agent runs those directly.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml; rustfmt.toml disable_all_formatting.
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String; &String has no impl). crates.io API blocked → sparse index index.crates.io.
