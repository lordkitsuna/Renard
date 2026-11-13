# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- 5d-2a final checks: /x/dash/{id}.mpd server manifest; api unit + server route tests passing; detached standard checks running.

## Done
- 5d-2a: server DASH manifest /x/dash/{videoId}.mpd — static on-demand MPD (AdaptationSets by mime+codec, itag dedup, proxied BaseURLs, SegmentBase ranges, bandwidth asc), xml_escape unit-tested; 400 invalid id / missing suffix, 404 live-or-none, 503 throttled; 9 api unit + 7 no-net route + 1 ignored live tests
- 5d-1: player island v1 — player.js (native muxed progressive video via /streams) fills #player-slot; quality/subtitles/resume/prefs/shortcuts; hashed /ui/static asset; 6 web unit + 7 no-db route tests
- 5c-2: channel page — /ui/channel/{id} + /more htmx load-more, 400/404/502 friendly pages, live pinned first, escaped/truncated description; 6 unit + 7 no-db route tests
- 5c-1: search page — /ui/search + /ui/search/more htmx load-more, vendored htmx 2.0.4 (?v= hash asset), 502 page / swappable fragment errors, q truncation; 12 web unit + 9 no-db route tests
- 5b: web crate skeleton — maud layout, login + home pages, embedded dark-first CSS (?v= hash caching), safe_href item card; 12 unit + 5 route tests; Topcoat rejected after spike
## Next
- Phase 5d-2b: Shaka Player vendored (DASH for HD, HLS for live) + CSP edit (see PLAN.md "Player roadmap").

## Notes / gotchas
- Builders reject `cargo search`/`cargo fetch` (Permission denied) — main agent runs those directly.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml.
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String; &String has no impl). crates.io API blocked → sparse index index.crates.io.
