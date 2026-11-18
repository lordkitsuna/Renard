# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- 7a done; Phase 7 in progress (next: 7.1 SponsorBlock + dearrow endpoints)

## Done
- 7a: Piped compat gaps — /c/{name} (reuses channel::user; JSON not 302), /registered/badge (302 shields.io + max-age=30; no-db 404 not_found envelope), /opensearch/suggestions ([q,[sugg]] JSON + max-age=600), CORS preflight (OPTIONS→200 empty, no ACAO anywhere; layer on final merged router in app.rs), /config registrationDisabled now follows settings; 10 route tests (2 ignored db)
- 5i-3: lockup items carry real durations (vendor patch: badges array + live/upcoming positive evidence; 9 unit + 3 ignored live tests; re-probe 0 negatives on all six endpoints; step 7 no-op)
- 5i-1: feed/channel/search cards live only on positive evidence (stream_kind in card.rs; unknown duration not live) + missing playlist → 404 page & /more fragment (fragment_not_found); 2 unit + 1 ignored + 2 route tests; live 30 cards / 0 LIVE
- 6.2-sec: forwarded client addr trusted only from private/loopback peer (client_key reuses trusted_peer, now pub(crate); 6 unit + 1 route test; INSTALL.md + config.example.toml note)
- 6.4: plain-Vec list fields accept missing/null (shared serde_support::null_as_default; 18 fields, 9 structs; byte-identical serialization; 14 tests: 6 serialization + 8 deserialization)
- 6.2: deployment files (deploy/rustpiped.service 0600 config + hardening + SIGTERM, deploy/config.example.toml all sections, deploy/nginx.example.conf TCP+unix notes keepalive no-buffering 2000k, docs/INSTALL.md); test deploy_example_config_parses via CARGO_MANIFEST_DIR

## Next
- Phase 7: next sub-step 7.1 SponsorBlock + dearrow endpoints (per PLAN.md Phase 7 table; out of 7a scope: /clips/{id}, /rss/playlists/{id} → 7b, /webhooks/pubsub, /storage/*, /version). Browser smoke (5k) and 5h-2 player.js split still pending from Phase 5/6.

## Notes / gotchas
- Builders reject `cargo search`/`cargo fetch` (Permission denied) — main agent runs those directly.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml.
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String; &String has no impl). crates.io API blocked → sparse index index.crates.io.
- Known flake: `comment_with_replies_has_replies_page` — rerun once, report, don't touch.
