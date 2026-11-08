# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- 4.3b done: Piped account routes (register/login/logout/user delete) + db delete_user; all checks green. Next: 4.3c first-account bootstrap.
- All workspace tests pass; all live (ignored) tests pass.

## Done
- 4.3b: Piped account routes — api/accounts.rs POST /register /login /logout /user/delete (Authorization token, optional Bearer prefix, 404 without db), ApiError.unauthorized; db delete_user; 6 unit + 11 route tests (10 ignored).
- 4.3a: server wiring — [db] database_url (redacted Debug)/max_connections 1..=100, [accounts] registration_enabled/session_ttl_days 1..=3650; connect+migrate at startup; ApiState.db/accounts.
- 4.2: crates/auth — argon2id hash/verify (OnceLock dummy hash), 32-byte hex session tokens + sha256, username/password validators; 16 unit tests ok.
- 4.1: crates/db — sqlx 0.9 runtime pool, embedded migration (users/sessions), users+sessions repos, TestDb throwaway schema (.agent-db-url); 11 ignored db tests ok.
- 3.14a: split extractor test files over 300 lines into directory modules: rate_limited_extractor/tests/{mod,circuit,limiter,misc,music}.rs (6 tests) and cached_extractor/tests/{mod,coalescing,hit_miss,misc,music,negative_cache,stale,ttl_expiry}.rs (12 tests); git mv + line-range cuts, `use super::*;` per topic file; no behaviour change.

## Next
- 4.3c: first-account bootstrap (register the first account when the users table is empty); re-read PLAN.md Phase 4 account routes section before starting.

## Notes / gotchas
- Builders reject `cargo search`/`cargo fetch` (Permission denied) — main agent runs those directly.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml; rustfmt.toml disable_all_formatting.
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String; &String has no impl). crates.io API blocked → sparse index index.crates.io.
