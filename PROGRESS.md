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
- 1.2a.1: Piped-Backend-compatible stream values in convert.rs: `split_mime` (base type + `codecs="..."` param, unit-tested); mimeType = base only; codec = full codecs value (fallback: short enum name); format strings MPEG_4/WEBM/v3GPP (video), M4A/WEBMA/WEBMA_OPUS (audio, Opus only for WEBMA_OPUS); audio quality `"{n} kbps"` from average_bitrate; audioTrackType Java names ORIGINAL/DUBBED/DUBBED(=DubbedAuto)/DESCRIPTIVE, else None; range helpers take `Option<&Range<u32>>`. Network test asserts mime has no `;`, codec non-empty, itag-140 mp4a.* + M4A.
- 1.2a: crates/extractor: `Extractor` trait (RPITIT `streams(&self, &VideoId) -> Result<Streams, ExtractError>`), `ExtractError` (thiserror: NotFound / Unavailable{reason} / Upstream(#[from] rustypipe Error)), `RustyPipeExtractor::new(storage_dir)` mapping ONLY `query().player(id)` via pure fns in convert.rs (7 unit tests). Mapping: format names MP4/WEBMA/3GP, M4A/WEBMA_OPUS; codecs avc1/vp9/av01/mp4a/opus; track types kebab-case; videoOnly streams first; bitrate bits/s; ranges i32 (-1 if None); mime verbatim. model: `VideoId` newtype (try_new/FromStr, 11 chars [A-Za-z0-9_-], thiserror); `uploaded` documented epoch-ms, json tests use ms. 1 ignored network test (dQw4w9WgXcQ) passes. thiserror 2.0.21 workspace dep. Older sub-steps (0.1–1.1) in HISTORY.md.

## Next
- 1.2b: extend `RustyPipeExtractor::streams` to call `query().video_details(id)` concurrently with player (tokio::join); fill from details: description (HTML), likes, upload_date, uploaded (ms), uploader_avatar, uploader_verified, uploader_subscriber_count, related_streams, chapters. Still -1/None/empty after 1.2a (do NOT fill in 1.2b): dislikes, category, license, visibility, lbry_id, meta_info, proxy_url; uploader_verified false only if details lacks it. Verify the rustypipe 0.11.4 `VideoDetails`/related-stream type shapes in vendored source before mapping. Update the ignored test's assertions as fields get filled.

## Notes / gotchas
- Subtitle.mimeType is hardcoded `text/vtt`; whether the rustypipe subtitle URL actually returns VTT is checked in phase 2 (proxy).
- rustc 1.99.1, edition 2024. Model types from 1.1 live in crates/model/src/streams.rs (camelCase, Jackson-style, nulls written).
- rustypipe model types are `#[non_exhaustive]` and enums are too: in tests construct them via `serde_json::from_value` with ALL fields; matches on rustypipe enums need a `_` arm.
- `std::ops::Range<u32>` is not Copy: range helpers take `Option<&Range<u32>>` (call with `.as_ref()`).
- Model lists are plain `Vec`: upstream `null` fails deserialization; `#[serde(default)]` deferred to 6.4 (noted in PLAN.md).
- [[bin]] rustpiped needs explicit `path = "src/main.rs"` (package name is `server`).
- sqlx runtime queries only (query_as + FromRow, sqlx::migrate!); no query! macros. Old schema: hbm2ddl validate + liquibase changelog; port in 4.1.
- Player = shaka-player 5.1.0 + SABR adapter; SABR is new (old Piped has none). piped-proxy: no client-side POST (fixed-body POST upstream only); our proxy adds streamed POST passthrough (2.5).
- rustypipe 0.11.4 API: `RustyPipe::builder().storage_dir(p).build()?` then `.query().player(id)`. Without botguard the client order is Ios, Tv (no PO token); Desktop/DesktopMusic/Mobile need rustypipe-botguard.
- .agent-tmp/rustypipe-main: clone of codeberg main (rev c93bafd8, 2026-08-03) kept for the SABR local-patch sub-step. reqwest pinned 0.12.28 = rustypipe's version. Resolver 3 (edition 2024).
