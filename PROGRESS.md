# rustpiped — progress

## Goal
Rust rewrite of Piped: single binary + PostgreSQL, axum/maud, compatible public JSON API.

## State
- 5d-2b: committed — Shaka 5.3.4 vendored + watch-page DASH/HLS with native fallback + CSP blob media; all 5 checks green.

## Done
- 5d-2b: Shaka 5.3.4 vendored (sha256-verified, Apache-2.0 sidecar) + watch-page DASH HD / live HLS with one-attempt native fallback; CSP `media-src 'self' blob: https:`; 3 asset + 1 watch unit + 5 route tests
- 5d-2a-fix: MPD mimeType (allowlist, base-MIME set key), AudioChannelConfiguration before BaseURL, proxy-only URLs; 5 unit + 1 route tests; all checks green
- 5d-2a: server DASH manifest /x/dash/{videoId}.mpd — static on-demand MPD (AdaptationSets by mime+codec, itag dedup, proxied BaseURLs, SegmentBase ranges, bandwidth asc), xml_escape unit-tested; 400 invalid id / missing suffix, 404 live-or-none, 503 throttled; 9 api unit + 7 no-net route + 1 ignored live tests
- 5d-1: player island v1 — player.js (native muxed progressive video via /streams) fills #player-slot; quality/subtitles/resume/prefs/shortcuts; hashed /ui/static asset; 6 web unit + 7 no-db route tests
- 5c-2: channel page — /ui/channel/{id} + /more htmx load-more, 400/404/502 friendly pages, live pinned first, escaped/truncated description; 6 unit + 7 no-db route tests
## Next
- Phase 5d-3 (SABR scout).

## Notes / gotchas
- Builders reject `cargo search`/`cargo fetch` (Permission denied) — main agent runs those directly.
- Vendored rustypipe in vendor/ (patched, see vendor/rustypipe/PATCHES.md); [patch.crates-io] in workspace Cargo.toml.
- sqlx 0.9: dynamic SQL needs SqlSafeStr; use sqlx::AssertSqlSafe(format!(...)) (owned String; &String has no impl). crates.io API blocked → sparse index index.crates.io.
