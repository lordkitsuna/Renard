# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- 6.3 done; Phase 6 complete

## Done
- 6.3: release build verified as a real binary (all-default profile, 35 MB ELF, live smoke + manual tables pass no-db & db, RSS ~45.5 MiB, SIGTERM clean; release db binary left running on 8099)
- 5i-3: lockup items carry real durations (vendor patch: badges array + live/upcoming positive evidence; 9 unit + 3 ignored live tests; re-probe 0 negatives on all six endpoints; step 7 no-op)
- 5i-1: feed/channel/search cards live only on positive evidence (stream_kind in card.rs; unknown duration not live) + missing playlist → 404 page & /more fragment (fragment_not_found); 2 unit + 1 ignored + 2 route tests; live 30 cards / 0 LIVE
- 6.2-sec: forwarded client addr trusted only from private/loopback peer (client_key reuses trusted_peer, now pub(crate); 6 unit + 1 route test; INSTALL.md + config.example.toml note)
- 6.4: plain-Vec list fields accept missing/null (shared serde_support::null_as_default; 18 fields, 9 structs; byte-identical serialization; 14 tests: 6 serialization + 8 deserialization)
- 6.2: deployment files (deploy/rustpiped.service 0600 config + hardening + SIGTERM, deploy/config.example.toml all sections, deploy/nginx.example.conf TCP+unix notes keepalive no-buffering 2000k, docs/INSTALL.md); test deploy_example_config_parses via CARGO_MANIFEST_DIR

## Next
- Phase 6 complete. Next: browser smoke test step (5k) once the headless browser is installed; then 5h-2 player.js split; then Phase 7 planning

## Notes / gotchas
- Builders reject `cargo search`/`cargo fetch` (Permission denied) — main agent runs those directly.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml.
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String; &String has no impl). crates.io API blocked → sparse index index.crates.io.
- Known flake: `comment_with_replies_has_replies_page` — rerun once, report, don't touch.
