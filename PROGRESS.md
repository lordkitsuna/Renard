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
- 2.2.1: crates/proxy — image routing by host, not path. Deleted `IMAGE_PATH_PREFIXES`/`is_image_path` (+their tests) and the `PathNotAllowed` variant; added `IMAGE_DOMAINS` = ytimg.com/ggpht.com/googleusercontent.com + `is_image_host` (+2 tests: subdomains true, googlevideo/youtube/evilytimg/ytimg.com.evil.com false). Handler: any path, host from `host` (upstream_url allowlists strictly) must be an image host else `HostNotAllowed` 400. Router: `/videoplayback` + single catch-all `/{*rest}` → image handler. Live tests: image_passthrough kept (/vi/...hqdefault.jpg 200 image/jpeg CORS *), `non_image_host_is_rejected` now NOT ignored (googlevideo.com host → 400, no network), added ignored `avatar_passthrough` (streams dQw4w9WgXcQ, uploader_avatar `yt3.ggpht.com`, path `/_ShEGOdg-...` hash-style no prefix → 200 image/). STYLE.md final-review section rewritten (main agent does it); AGENTS.md helper-review line → self-review.
- 2.2: crates/proxy — image passthrough (superseded by 2.2.1 re: path routing). Moved `response_headers`/RESPONSE_HEADERS (+3 tests) → response_headers.rs, `query_pairs` → query_pairs.rs (+2 tests), all `pub(crate)`; `USER_AGENT` pub(crate). image_proxy.rs handler: upstream GET with USER_AGENT, upstream status, `response_headers(&_, None)`, streamed body. proxy_config unchanged. No avif/webp transcoding (later option).
- 2.1.1: crates/proxy fixes. (a) Response headers were wiped by `*headers_mut() = cors_headers()`: new pure `response_headers(&HeaderMap, Option<&str>)` in video_playback.rs (CORS + RESPONSE_HEADERS copied via `HeaderValue` conversion + content_range override, inserted after copies); handler assigns it; proxy_error.rs uses `headers_mut().extend(cors_headers())` so text/plain stays; `range_header.unwrap()` → `if let Some`. Unit tests for response_headers (copy, CORS, override, set-cookie/alt-svc not copied). (b) Host bypass: upstream_url lowercases the host, rejects empty or any char outside `[A-Za-z0-9.-]` (HostNotAllowed), and after parse requires `url.host_str() == Some(host)`. New unit tests (7 special-char hosts rejected, uppercase accepted). Live test now also asserts Content-Range `bytes 0-1023/` and Content-Type `audio/`; ran: content-range=bytes 0-1023/3449447, content-type=audio/mp4. PLAN.md item 4 (proxy inventory) rewritten (deny-list facts + "allow-list instead (2.1)").
- 1.2b: `streams()` now fetches player + `video_details` concurrently (`tokio::try_join`, both required, errors via `map_error`). convert.rs `apply_details` fills: description = HTML via rustypipe `ToHtml` (links left as rustypipe produces — rewrite to proxy deferred, Piped-Backend does not rewrite them either; Piped frontend purifies client-side), likes (like_count, else -1), uploaded (publish epoch ms, else -1), upload_date (RFC 3339 via `date.format(&Rfc3339)`, else publish_date_txt, else None), uploader_verified (`Verification::verified()`), uploader_subscriber_count (else -1), uploader_avatar (best channel avatar); details' channel name/id preferred over player's. `stream_item_from_video_item` fills related_streams from recommended page 1 (url `/watch?v=`, type `stream`, uploaded_date = textual); `chapter_from` fills chapters (image = best thumbnail, start = seconds). Unit tests for both (JSON-built). Ignored network test asserts description/likes/uploaded/uploadDate/avatar/related; sample dQw4w9WgXcQ: title "Rick Astley - Never Gonna Give You Up (Official Video) (4K Remaster)", likes 19491920, uploaded 1256428800000, uploadDate 2009-10-25T00:00:00Z, avatar present, related 20, chapters 0. Workspace dep `time 0.3` (formatting); time 0.3.55 has NO `to_rfc3339` method. Still -1/None/empty (not obtainable from rustypipe): dislikes, category, license, visibility, lbry_id, meta_info; proxy_url arrives with phase 2. Older sub-steps (0.1–1.2a) in HISTORY.md.

## Next
- 2.3: crates/proxy — DASH/HLS manifest rewriting (dash/hls query params, rewrite media URLs to local proxy paths), per PLAN.md `## 2`.

## Notes / gotchas
- Proxy upstream query must be forwarded verbatim (percent-encoded bytes unchanged): `url::Url::query_pairs_mut().append_pair` double-encodes `%` → breaks YouTube `sig` (403). Build the raw query string and `Url::parse` it. Verified: raw curl returns 206, append_pair returned 403.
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
