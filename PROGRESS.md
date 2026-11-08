# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- 4.3c done: `rustpiped create-user <USERNAME> [--admin]` — password from stdin only; all checks green incl. live (ignored). Next: 4a-1 subscriptions.
- All workspace tests pass; all live (ignored) tests pass.

## Done
- 4.3c: create-user subcommand — server/src/cli.rs (clap parse_args, read_password_line, create_user with auth validators + spawn_blocking hash) + cli_tests.rs (14 unit + 3 ignored TestDb); main.rs dispatch; needs [db] database_url; stdout only "created user <name>".
- 4.3b: Piped account routes — api/accounts.rs POST /register /login /logout /user/delete (Authorization token, optional Bearer prefix, 404 without db), ApiError.unauthorized; db delete_user; 6 unit + 11 route tests (10 ignored).
- 4.3a: server wiring — [db] database_url (redacted Debug)/max_connections 1..=100, [accounts] registration_enabled/session_ttl_days 1..=3650; connect+migrate at startup; ApiState.db/accounts.
- 4.2: crates/auth — argon2id hash/verify (OnceLock dummy hash), 32-byte hex session tokens + sha256, username/password validators; 16 unit tests ok.
- 4.1: crates/db — sqlx 0.9 runtime pool, embedded migration (users/sessions), users+sessions repos, TestDb throwaway schema (.agent-db-url); 11 ignored db tests ok.

## Next
- 4a-1: subscriptions (subscribe/subscribe-next) + feed routes per PLAN.md Phase 4a; re-read the PLAN.md section before starting.

## Notes / gotchas
- Builders reject `cargo search`/`cargo fetch` (Permission denied) — main agent runs those directly.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml; rustfmt.toml disable_all_formatting.
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String; &String has no impl). crates.io API blocked → sparse index index.crates.io.
