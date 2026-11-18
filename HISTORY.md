# rustpiped — history (archived from PROGRESS.md)

## Archived from PROGRESS.md (7a)

- 6.3: release build verified as a real binary (all-default profile, 35 MB ELF, live smoke + manual tables pass no-db & db, RSS ~45.5 MiB, SIGTERM clean; release db binary left running on 8099)

## Archived from PROGRESS.md (6.3)

- 6.2: deployment files (deploy/rustpiped.service 0600 config + hardening + SIGTERM, deploy/config.example.toml all sections, deploy/nginx.example.conf TCP+unix notes keepalive no-buffering 2000k, docs/INSTALL.md); test deploy_example_config_parses via CARGO_MANIFEST_DIR

## Archived from PROGRESS.md (6.2-sec)

- 5h-1: per-playlist remember toggle (web playlist_prefs.rs POST db→4KiB→origin→session→csrf→id→0/1→set→303; page form; item links &list; watch data-no-history; JS skip; 4+7 tests)

## Archived from PROGRESS.md (6.2)

- 5j-2: YouTube-style URLs 303→/ui (web youtube_urls.rs merged into pages.rs; t→seconds; @handle→UC id via channel_by_name; wants_html on /channel,/user; /→/ui/; 5 unit + 12 route tests)

## Archived from PROGRESS.md (6.4)

- 5f-4: web watch history POST /ui/history (db→4KiB→origin→session→csrf→id→clamp→enabled; player-history.js 30s/pause/ended/pagehide beacon; 5f-3 touch fix when since absent; 11 route + 3 asset tests)
- 5i-2: probe duration -1 on running binary (channel 30/30, feed 30/30, playlist 102/102, relatedStreams 20/20, search 0/19, /streams top-level ok) + root cause (lockup length badge only, no fallback, None→-1); web pinning fix blocked on STOP-AND-LIST conflict (no code/test edits, no commit)

## Archived from PROGRESS.md (5j-2)

- 5j-1: /config extensions key (10 kebab names, last field; api/extensions.rs single source: extension_names(has_db,ryd)+state wrapper; 4 db groups only with db, ryd config-gated; json_fields_match_piped +new key; 2 unit + 3 route (1 ignored) tests; smoke 8098/8099 arrays match)

## Archived from PROGRESS.md (5j-1)

- 5f-3: feed filters hide watched / new since last visit (migration last_feed_seen_at; db watched_video_ids + feed_seen_at/touch_feed_seen; api web_feed.rs; web feed_filter.rs pure module + toolbar; touch only plain page 1 w/o since, failure ignored silently; 3 pure + 6 ignored route tests)

## Archived from PROGRESS.md (4c-4)

- 5f-1: mini-player → player-mini.js island (byte-identical cut, own state from rp:player-ready, rpMiniPlayer.clear + rpPlayer.toMini/fromMini registration); player.js 944→845; 4 asset + 1 watch + 2 route tests

## Archived from PROGRESS.md (5f-3)

- 5d-5b: persistent mini-player (hx-preserve #mini-player in layout body; toMini/fromMini/clearMini in player.js, beforeSwap + boot-mini in ui.js, mini CSS; login checked signed out); 1 layout + 2 asset + 1 route tests; player.js 944 lines (accepted, split later)

## Archived from PROGRESS.md (5f-1)

- 5e-3: subscriptions import/export UI — page Export links (4 formats) + multipart Import form; api `export_parts` shared with /x (byte-identical); 4 unit + 4 non-ignored / 7 ignored route tests; .sub-notice/.sub-export/.sub-import CSS

## Archived from PROGRESS.md (5e-3)

- 5d-4: SponsorBlock segments + skip controls + chapters — split to player-sb.js asset (rp:player-ready contract, 8 categories auto/manual/off, segbar, settings, chapter links); 4 asset + 3 route tests

## Archived from PROGRESS.md (5e-1)

- 5d-2b: Shaka 5.3.4 vendored (sha256-verified, Apache-2.0 sidecar) + watch-page DASH HD / live HLS with one-attempt native fallback; CSP `media-src 'self' blob: https:`; 3 asset + 1 watch unit + 5 route tests

## Archived from PROGRESS.md (5d-5b)

- 5d-2a-fix: MPD mimeType (allowlist, base-MIME set key), AudioChannelConfiguration before BaseURL, proxy-only URLs; 5 unit + 1 route tests; all checks green

## Archived from PROGRESS.md (5d-3)

- 5c-4: playlist page /ui/playlist/{id} + /more htmx load-more, web-local valid_playlist_id (stricter than JSON), friendly 400/404/502 pages, swappable fragment error; 6 unit + 8 no-db route tests

## Archived from PROGRESS.md (5c-4)

- 5c-2: channel page — /ui/channel/{id} + /more htmx load-more, 400/404/502 friendly pages, live pinned first, escaped/truncated description; 6 unit + 7 no-db route tests

## Archived from PROGRESS.md (4d-1)

- 4c-4c: feed_rss.rs — roxmltree 0.20 dep; parse_channel_feed (Atom, valid ids, cap 100), feed_url (local id, max 64), fetch_channel_feed (30 s timeout, 2 MiB TooLarge); 14 unit tests (4 vs local listener).

## Archived from PROGRESS.md (4c-4d-2a)

- 4c-4d-1: feed_refresh.rs refresh_channel — RSS feed only detects new video ids, extractor channel page fetched at most once when any is new, videos stored as JSON feed rows newest-first (cap 200); 2 pure + 6 ignored db tests (local RSS listener + TestDb + counting StubExtractor).

## Archived from PROGRESS.md (4c-4d-1)

- 4c-3a: metadata_cache table (service default 'youtube', kind, cache_key, payload jsonb, fetched_at) + get/put/delete/delete_older_than db fns (age in SQL); 7 ignored db tests.

## Archived from PROGRESS.md (4c-4c)

- 4c-2: /x/playlist-prefs routes (GET list, PUT upsert, DELETE idempotent) in crates/api/src/playlist_prefs.rs, camelCase {playlistId,rememberPositions}, local id rule [A-Za-z0-9_-] 1..=128, reuses authenticate/ApiError/no-db guard from history.rs; 3 unit + 1 no-db + 6 ignored route tests.

## Archived from PROGRESS.md (4c-4b)

- 4c-4a: migration 20261110000003_feed_store.sql (channel_feed_state + feed_items, service default 'youtube', bigint ms epochs) + feed_store.rs state fns (list_subscribed_channel_ids, ensure_channel_feed_state spread first refresh, claim_due_channels 10-min lease SKIP LOCKED, finish_channel_refresh SQL interval rule == next_interval_secs + 20% jitter, delete_unsubscribed_feed_state); pure next_interval_secs (min 900 / max 21600 / initial 1800); 3 unit + 9 ignored db tests.

## Archived from PROGRESS.md (4c-3c)

- 4b-2-e2: review fixes — page_window saturating_mul (overflow), added_date bound 0..=253402300799000 ms (shared valid_added_date, 400), at_epoch_millis Result/DbError::InvalidInput (no panic), append playlist lock FOR UPDATE; 2 unit + 2 ignored route + 2 ignored db tests.

## Archived from PROGRESS.md (4c-3b)

- 4b-2-e1: shared LtChannel type (subscriptions.rs), v1 video field caps (title 1000/thumb 2048/name 200/id 64) on playlist append + history PUT, 3 unit + 2 ignored route tests, PLAN.md 4b-2 section.

## Archived from PROGRESS.md (4c-3a)

- 4b-2-d: v1 playlist_bookmarks routes (list/get/upsert/delete, both slash forms, no-db 404); local valid_public_playlist_id + playlist name/desc validators; 1 no-db + 8 ignored route tests.

## Archived from PROGRESS.md (4c-1)

- 4b-2-b: v1 playlists routes (list/create/get/update/delete, add/remove video, both slash forms); reuses Piped name/desc/video-id validators + db delete_playlist; 5 unit + 1 no-db route test + 9 ignored route tests.

## Archived from PROGRESS.md (4a-4)

- 4.3c: create-user subcommand — server/src/cli.rs (clap parse_args, read_password_line, create_user with auth validators + spawn_blocking hash) + cli_tests.rs (14 unit + 3 ignored TestDb); main.rs dispatch; needs [db] database_url; stdout only "created user <name>".

## Archived from PROGRESS.md (4a-3)

- 4.3b: Piped account routes — api/accounts.rs POST /register /login /logout /user/delete (Authorization token, optional Bearer prefix, 404 without db), ApiError.unauthorized; db delete_user; 6 unit + 11 route tests (10 ignored).

## Archived from PROGRESS.md (4a-2)

- 4.3a: server wiring — [db] database_url (redacted Debug)/max_connections 1..=100, [accounts] registration_enabled/session_ttl_days 1..=3650; connect+migrate at startup; ApiState.db/accounts.

## Archived from PROGRESS.md (4.3d)

- 4.1: crates/db — sqlx 0.9 runtime pool, embedded migration (users/sessions), users+sessions repos, TestDb throwaway schema (.agent-db-url); 11 ignored db tests ok.

## Archived from PROGRESS.md (4.3c)

- 3.14a: split extractor test files over 300 lines into directory modules: rate_limited_extractor/tests/{mod,circuit,limiter,misc,music}.rs (6 tests) and cached_extractor/tests/{mod,coalescing,hit_miss,misc,music,negative_cache,stale,ttl_expiry}.rs (12 tests); git mv + line-range cuts, `use super::*;` per topic file; no behaviour change.

## Archived from PROGRESS.md (4.3b)

- 3.13a: RYD relay in /streams: RydClient GET {ryd_url}/votes?videoId=, dislikes=likes*(5-rating)/(rating-1) when dislikes<0 && likes>=0; [relay] ryd_url/enabled/timeout_ms; unit 6 + client 4 + route 4 + live 1.

## Archived from PROGRESS.md (4.3a)

- 3.5.1c: music layer — cache wired (music:<filter>:<query> / music:<token>, search TTLs); rate limiter already covered as of 3.5.1b; map_error → extract_error.rs (289 lines); 4 unit tests.

## Archived from PROGRESS.md (4.1)

- 3.5.1a: MusicSearchKind (model) + 4 pure music search converters (extractor, pub fns, no wiring); 11 unit tests.

## Archived from PROGRESS.md (3.14a)

- 3.5.1p: vendored rustypipe patch — AlbumItem.playlist_id (OLAK5uy_...) from search album overlay (musicPlayButtonRenderer/playNavigationEndpoint), 2 album-page sites None.

## Archived from PROGRESS.md (3.5.1d)

- 3.12c: cache_section.rs unit tests (3 fns + assert_cache_eq) moved to sibling cache_section_tests.rs via #[path]; no behaviour change.

## Archived from PROGRESS.md (3.5.1c)

- 3.12b: shared image-proxy helpers in crates/api/src/proxy_images.rs (10 fns, bodies copied by line range from channel/playlist/comments/search); call sites call crate::proxy_images::*; no behaviour change (215 pass, 30 live pass).

## Archived from PROGRESS.md (3.5.1b)

- 3.12a: split app_routes.rs into tests/common/mod.rs + 8 topic route files (29–198 lines); 41 tests moved by line-range copy, no behaviour change (40 + 1 ignored live).

## Archived from PROGRESS.md (3.5.1a)

- 3.7d3: inbound per-IP rate limits ([limits] TOML, governor middleware in api, peer IP + trusted XFF, 429+Retry-After, healthcheck/proxy exempt; 7 integration + 3 unit tests)

## Archived from PROGRESS.md (3.12c)

- 3.7d1: Cache-Control headers on public API routes (api/cache_control.rs, 2xx only) + housekeeping (AGENTS scout rule, PLAN bullet, vendor allow+PATCHES 5); unit + 6 integration tests.

## Archived from PROGRESS.md (3.12b)

- 3.11a: relay crate (SponsorBlock + DeArrow): hash-prefix lookups (sha2 0.10), alea PRNG port, moka caches, server fall-through; 7+3+2 tests.

## Archived from PROGRESS.md (3.12a)

- 3.9b: comment routes (comments + nextpage), api/comments.rs; stub + live tests; Step 0 playlist_convert wiring; vendor avatar fallback patch, 7 vendor src files differ from registry.

## Archived from PROGRESS.md (3.7d3)

- 3.9a: `Comment`/`CommentsPage` model + extractor comments/comments_next (comments_convert, cache+rate layers); 6 unit + 3 live tests (dQw4w9WgXcQ).

## Archived from PROGRESS.md (3.8b)

- 3.6c: api channel routes + id/nextpage/data validation; stub tests in app_routes.rs, live test server/tests/live_channel.rs; restored extractor live_channel.rs assertions; PLAN.md renumbered 3.7+.

## Archived from PROGRESS.md (3.8p)

- 3.7a: in-memory caching layer (`CachedExtractor`, moka 0.12.16; per-method TTLs, coalescing, errors not cached); `ExtractError: Clone` (Upstream→Arc); tokio "time" feature for extractor.

## Archived from PROGRESS.md (3.4b)

- 3.4b: crates/extractor — search, next page, suggestions (rustypipe). Extractor trait +3 methods `search`/`search_next`/`suggestions`; `ExtractError::BadNextPage` (400 via api `streams.rs` match arm — user-approved extra file). `search_convert.rs`: `search_result(paginator, item_type, corrected, visitor_data)` → model `SearchResult` (untagged ContentItem per shape); YouTube returns a channels shelf even for video-filtered searches, so items are filtered by requested type (`matches_type`; type carried in the token). `NextPage` gains `#[serde(default)] item_type: Option<ItemTypeToken>`; rustypipe `ItemType` has no serde derives → private `ItemTypeToken` enum + `from_item_type`/`to_item_type`. Music filters → `SearchResult::default()` without a request (PLAN.md 3.5.1). `Cargo.toml`: serde_json → [dependencies], `serde = { workspace = true }`. `tests/live_search.rs`: 5 ignored. Unit tests 11 (search_convert). User-approved extra files: `crates/api/src/streams.rs` (BadNextPage arm), `crates/server/tests/app_routes.rs` (3 StubExtractor methods + use). Build/clippy/fmt clean; workspace tests pass; all 12 ignored live pass (7 existing + search_videos_are_streams, search_channels_are_channels, search_playlists_are_playlists, search_next_page_differs_from_first, suggestions_are_non_empty). PLAN.md 3.4b [done] + 3.5.1 line.
- 3.4a: crates/model search JSON types. New `search.rs`: `SearchResult { items, nextpage, suggestion, corrected }`; untagged `ContentItem { Stream(StreamItem), Channel(ChannelItem), Playlist(PlaylistItem) }` (each shape's own `type` field; shapes share no required fields); `ChannelItem` (url, r#type, name, thumbnail, description, subscribers i64, videos i64, verified) and `PlaylistItem` (url, r#type, name, thumbnail, uploaderName, uploaderUrl, uploaderVerified, playlistType, videos i64) — camelCase, `r#type`, nullable strings `Option<String>` except url/type/thumbnail, StreamItem style. `SearchFilter` 9 values (all, videos, channels, playlists, music_songs/videos/albums/playlists/artists): `FromStr` (unknown → thiserror `InvalidSearchFilter` newtype), `as_str()`, `is_music()`. lib.rs re-exports incl. `InvalidSearchFilter`. `tests/search_json.rs`: key-set tests (8 / 9 keys), SearchResult with one item per kind → right `type` values + round-trip, filter parse/as_str round-trip ×9, "nope" fails, is_music flags. AGENTS.md +1 line (Helpers: verify facts with one `rg -n`, never whole-file re-reads). PLAN.md: 3.4a [done], 3.4b extractor search/next/suggestions, 3.5 = API routes (search + suggestions — replaces old 3.5 "channel + channel tabs + nextpage" line). Build/clippy/fmt clean; workspace + ignored live all pass (streams_for_known_video, image_passthrough, avatar_passthrough, hls_manifest_is_localized, videoplayback_range_passthrough, live_image_under_proxy_prefix, live_streams_are_proxied).
- AGENTS.md: checks go through builder subagents
- 3.3: crates/api — GET /streams/{videoId} with proxied URLs. model `streams.rs` +2 fields `server_abr_streaming_url`/`video_playback_ustreamer_config` (always null — rustypipe 0.11.4 has no SABR; convert.rs literal sets None [out-of-scope file, needed for build]; streams_json fixture 31 keys). config `data_dir` (default "data"; extractor storage `{data_dir}/rustypipe` created at startup; `ServerError::CreateDataDir`/`Extractor`). `proxy_streams` (stream_urls.rs, crate-private pure fn) via `proxy::proxied_url`: proxies thumbnail_url, uploader_avatar, hls, dash, PipedStream.url, related thumbnail/uploader_avatar, Subtitle.url, ChapterSegment.image, PreviewFrames.urls; proxy_url = base; uploaderUrl/description/meta_info untouched. 3 unit tests. `ApiState<E: Extractor> { extractor: Arc<E>, public_url_proxy_base, hash_secret }` (hand Clone; handler/router generic). `ApiError` (api_error.rs): invalid ID → 400, NotFound → 404, Unavailable{reason} → 500 (message = reason), Upstream → 502; body `{"error": kind, "message": text}`. Handler defaults `category` to "" (rustypipe never fills it; LibreTube doesn't null-check). axum 0.8 routes need `{videoId}` (not `:videoId`; v07 runtime check panics). server `app<E>(config, client, extractor)`; app_routes.rs StubExtractor + 400 test (both error keys); live_streams.rs (ignored): dQw4w9WgXcQ → 200, required keys non-null, every https string (outside description) prefixed by proxy base, itag 140 → strip origin → `Range: bytes=0-1023` → 206, 1024 bytes. `oneshot` consumes the Router → `.clone()` before each call. config.example.toml data_dir. Live top-level key count 31. Build/clippy/fmt clean; workspace + ignored live all pass (streams_for_known_video, image_passthrough, avatar_passthrough, hls_manifest_is_localized, videoplayback_range_passthrough, live_image_under_proxy_prefix, live_streams_are_proxied). PLAN.md 3.3 [done]; errors inventory + status-mapping line; phase-5 SABR note.
- AGENTS.md: session rules section (prompts now reference it)
- 3.2: SIGTERM shutdown, public_url, proxy URL signing, /config. server main.rs `shutdown_signal()`: `tokio::select!` ctrl_c / `signal(SignalKind::terminate())`, logs "rustpiped shutting down (SIGINT/SIGTERM)" to stderr. `public_url.rs` `PublicUrl(Url)` (http/https, host required, no query/fragment; trailing-slash trim on input string, not re-parse): `proxy_base()` = `as_str().trim_end_matches('/') + "/proxy"` (string concat; `Url::join` replaces last path segment), TryFrom<String>/FromStr/Default, 7 tests. `server_config.rs` `public_url: PublicUrl` `#[serde(default, deserialize_with = "public_url_from_str")]` (no `try_from` for non-String target; helper `value.parse().map_err(custom)`). `proxied_url.rs` `proxied_url(proxy_base, original, hash_secret) -> Option<String>`: https-only, appends `host` + `qhash` pairs via `query_pairs_mut().append_pair` (raw values already percent-safe; qhash excludes them per 2.4 rules); round-trip test through `upstream_url` (tamper → `BadQueryHash`). api `config.rs`: `ApiState { public_url_proxy_base }`, `ConfigResponse` (camelCase: imageProxyUrl, donationUrl, statusPageUrl, s3Enabled=false, registrationDisabled=true, countries=null — Constants.java:189-198), `async fn config` (closures don't satisfy `Handler`; named fn + `.with_state`). Tests: 7 public_url, 1 config parse, 5 proxied_url, 1 config JSON keys, 1 route (app_routes). Manual: TCP 18099 public_url https://example.com → /config 200 application/json correct fields; log "listening on" then "shutting down (SIGTERM)". reqwest http2 unchanged: 0.12.28 defaults include http2. PLAN.md 3.2 [done]; new `# Inventory: errors` (body `error`: SimpleErrorMessage.java:5, InvalidRequestResponse.java:6; 400/401/500 SimpleErrorMessage.java:9; video-unavailable/404 UNVERIFIED). Build/clippy/fmt clean; workspace tests pass.
- 3.1: crates/server — TOML config, TCP/Unix listen, /healthcheck, proxy under /proxy. Workspace deps: `clap 4.6` (resolves 4.6.7, derive), `toml 1.1` (resolves 1.1.8); tokio features + net/signal/fs. `listen_addr.rs` `ListenAddr { Tcp(SocketAddr), Unix(PathBuf) }` FromStr/Display/TryFrom(String)/Default 127.0.0.1:8080, serde `try_from = "String"`. `server_config.rs` `ServerConfig { listen, socket_mode (0o660), proxy: ProxySection { hash_secret: Option<String> } }` `#[serde(default, deny_unknown_fields)]`, `load(Option<&Path>)`; clap `--config`, exit 2 on config error. `app.rs` `app()`: `/healthcheck` (200 "OK") + `.nest("/proxy", proxy::router(...))`. main.rs: `ServerError` enum; bind (TcpListener async / UnixListener sync); stale socket removed only if `symlink_metadata` says socket else NotASocket; `set_permissions(socket_mode)`; `axum::serve(...).with_graceful_shutdown(ctrl_c)` (SIGINT only; SIGTERM in 3.2); socket file removed after serve. reqwest http2: workspace reqwest 0.12.28 default features already include http2 — nothing added. config.example.toml rewritten (TOML-only, secrets commented). Tests: 8 unit (listen_addr 4, server_config 4) + `tests/app_routes.rs`: healthcheck 200/OK, non-video host 400 no-network, no-prefix 404, ignored live image under /proxy. Manual: TCP 18099 healthcheck 200; Unix fresh (exit 124, mode 660) + stale run OK, healthcheck over socket 200; non-socket path rejected exit 1. Build/clippy/fmt clean; workspace + ignored live pass.
- 3.0: API route inventory for LibreTube (PLAN.md). Cloned reference/LibreTube (depth 1, gitignored). PLAN.md: new `# Inventory: API routes` (51 Piped routes; P1=18 / P2=33; EXT list: SponsorBlock, RYD, GitHub, LibreTube Sync, BotGuard) + `# Inventory: LibreTube` (proxy shape via ProxyHelper.unwrapUrl, /config fields, local extraction, playback). Phase 3.1 +3 lines (unix listen, reqwest http2, nginx doc), phase 7 +1 line (optional TLS/HTTP2/HTTP3). Phase order left as is. Key finding: current LibreTube master fetches ALL media locally via NewPipe (MediaServiceRepository.kt:47 hard-coded NewPipeMediaServiceRepository) — zero unauthenticated Piped calls; P1 routes are all phase-4 auth routes. No WEB/UMP GET gap for LibreTube. Chore: futures-util → workspace dep (proxy dev-dep).
- 2.5: crates/proxy — streamed POST passthrough for SABR/UMP (phase 2 complete). New `video_playback_post.rs`: `upstream_post(client, url, headers, body)` streams the client body via `reqwest::Body::wrap_stream(body.into_data_stream())` (never buffered), forwards only `content-type`/`accept` request headers (allow-list `FORWARDED_REQUEST_HEADERS`) + USER_AGENT; handler mirrors the GET checks in order: expire → upstream_url → `is_video_host`; upstream status, `response_headers(&_, None)`, streamed body. Router: `.post(video_playback_post)` on `/videoplayback` and `/videoplayback/{*rest}`. NO UMP transform (browser SABR adapter parses UMP; piped-proxy's UmpTransformStream is deliberately not ported). No new ignored live test: SABR POST needs a protobuf body + SABR URL, neither exposed by rustypipe 0.11.4; end-to-end deferred to phase 5. Dev-dep `futures-util = "0.3.34"` (proxy [dev-dependencies] only, for the 80×64 KiB chunk stream test). Tests: 3 new (streams_a_large_post_body 5 MiB, only_allowed_request_headers_are_forwarded, post_rejects_non_video_host) + mock gotcha: axum `Bytes` extractor default limit 2 MiB → 413, fixed with `axum::extract::DefaultBodyLimit::disable()` (note: it's in `extract`, not `body`). Build/clippy/fmt clean; workspace tests pass; 4 ignored live tests pass (image_passthrough, avatar_passthrough, hls_manifest_is_localized, videoplayback_range_passthrough).
- 2.4: crates/proxy — qhash, expire and rewrite request checks. `blake3 = "1.5"` (resolves 1.8.7) in [workspace.dependencies] + proxy. New `query_hash.rs` `query_hash(pairs, path, secret)`: BLAKE3 over sorted (key,value) pairs excluding `qhash`/`range`/`rewrite` (each key then value), then request path truncated at `/range/` if present, then secret; first 8 hex chars (URLUtils.java:121-131 / main.rs:292-360, scouts agree; values raw percent-encoded per qstring). `proxy_config.rs` `hash_secret: Option<String>` (Default None); `upstream_url.rs` requires a matching `qhash` when set, else new `BadQueryHash` 400 (all routes, since all handlers call upstream_url). New `expiry.rs` `is_expired(Option<&str>, now_secs)`: missing→false, garbage→true (reject, = piped-proxy parse failure), `now > expiry`; `video_playback.rs` applies it to videoplayback requests (main.rs:384-396), expired → new `Expired` 400. `manifest_proxy.rs` `should_rewrite(pairs)`: off only when the first `rewrite` pair is exactly `false` (main.rs:365); when off the body is returned unchanged and content-length is kept (removed only when rewriting). Unit tests: 9 query_hash (incl. self-generated vector `7f6802fa` for pairs host/pl, path /videoplayback, secret "secret" — NOT cross-checked with Java), 4 expiry, 4 qhash-gate, 1 should_rewrite. Build/clippy/fmt clean; all proxy tests pass incl. ignored (hash_secret None → checks inactive).
- 2.3.1: crates/proxy — per-route host checks + path-style videoplayback. Manifest handler now passes the FULL `request.uri().path()` to `upstream_url` (no prefix strip): deleted `MANIFEST_PREFIX` and the `strip_prefix().unwrap_or("")` line; fixed the 2.3 manifest path strip (the 2.3.1 live test had double-prefixed `/api/manifest{path}` to compensate, now it requests `{path}?host={host}`). Route kept at `/api/manifest/{*rest}` (video_playback.rs, mounted before the catch-all). New `host_match.rs` `is_host_under` pure helper (shared by image/manifest host checks). Live chain (dQw4w9WgXcQ): master 200 → variant 200 with `#EXTINF` → segment 200 (`/videoplayback/id/...`, application/octet-stream). Workspace build/clippy/fmt clean; full test suite passes.
- 2.3: crates/proxy — HLS/DASH manifest URL rewriting. New `manifest_proxy.rs` handler at `/api/manifest/{*rest}` (route added before catch-all in `video_playback.rs` router): strips the `/api/manifest` prefix → upstream path; host from `host` (allowlisted, must be `is_manifest_host` = googlevideo.com/youtube.com or subdomain, pure fn + unit tests) else `HostNotAllowed` 400; upstream GET with USER_AGENT, upstream status; content-type dispatch `application/x-mpegurl`|`application/vnd.apple.mpegurl` → `rewrite_hls`, `video/vnd.mpeg.dash.mpd`|`application/dash+xml` → `rewrite_dash`, unknown → passthrough; headers = `response_headers(&_, None)` with CONTENT_LENGTH removed. New `localize_url.rs`: `localize_url(url, base, allowed)` → `base.join(url)`, host check (equal or `.domain` suffix), returns `/{path}?{query-in-order}&host={host}` or None. `rewrite_hls`: rewrite `URI="https://..."` attrs first, then non-comment non-empty plain URL lines (trimmed, base.join); comments verbatim, trailing newline preserved. `rewrite_dash`: rewrite `BaseURL>(https://...)</BaseURL` with `escape_xml` (escapes `< > & ' "`); DASH IS implemented (piped-proxy rewrites BaseURL main.rs:599-610). No proxy_error.rs change. Live test `live_manifest.rs` (ignored, needs network): dQw4w9WgXcQ streams.hls → 200, no remaining `https://…googlevideo.com`, host= occurrences = 24. Non-ignored test `/api/manifest/x?host=i.ytimg.com` → 400. Workspace build/clippy/fmt clean; all proxy tests pass.
- 2.2.1: crates/proxy — image routing by host, not path. Deleted `IMAGE_PATH_PREFIXES`/`is_image_path` (+their tests) and the `PathNotAllowed` variant; added `IMAGE_DOMAINS` = ytimg.com/ggpht.com/googleusercontent.com + `is_image_host` (+2 tests: subdomains true, googlevideo/youtube/evilytimg/ytimg.com.evil.com false). Handler: any path, host from `host` (upstream_url allowlists strictly) must be an image host else `HostNotAllowed` 400. Router: `/videoplayback` + single catch-all `/{*rest}` → image handler. Live tests: image_passthrough kept (/vi/...hqdefault.jpg 200 image/jpeg CORS *), `non_image_host_is_rejected` now NOT ignored (googlevideo.com host → 400, no network), added ignored `avatar_passthrough` (streams dQw4w9WgXcQ, uploader_avatar `yt3.ggpht.com`, path `/_ShEGOdg-...` hash-style no prefix → 200 image/). STYLE.md final-review section rewritten (main agent does it); AGENTS.md helper-review line → self-review.
- 2.2: crates/proxy — image passthrough (superseded by 2.2.1 re: path routing). Moved `response_headers`/RESPONSE_HEADERS (+3 tests) → response_headers.rs, `query_pairs` → query_pairs.rs (+2 tests), all `pub(crate)`; `USER_AGENT` pub(crate). image_proxy.rs handler: upstream GET with USER_AGENT, upstream status, `response_headers(&_, None)`, streamed body. proxy_config unchanged. No avif/webp transcoding (later option).
- 2.1.1: crates/proxy fixes. (a) Response headers were wiped by `*headers_mut() = cors_headers()`: new pure `response_headers(&HeaderMap, Option<&str>)` in video_playback.rs (CORS + RESPONSE_HEADERS copied via `HeaderValue` conversion + content_range override, inserted after copies); handler assigns it; proxy_error.rs uses `headers_mut().extend(cors_headers())` so text/plain stays; `range_header.unwrap()` → `if let Some`. Unit tests for response_headers (copy, CORS, override, set-cookie/alt-svc not copied). (b) Host bypass: upstream_url lowercases the host, rejects empty or any char outside `[A-Za-z0-9.-]` (HostNotAllowed), and after parse requires `url.host_str() == Some(host)`. New unit tests (7 special-char hosts rejected, uppercase accepted). Live test now also asserts Content-Range `bytes 0-1023/` and Content-Type `audio/`; ran: content-range=bytes 0-1023/3449447, content-type=audio/mp4. PLAN.md item 4 (proxy inventory) rewritten (deny-list facts + "allow-list instead (2.1)").
- 1.2b: `streams()` now fetches player + `video_details` concurrently (`tokio::try_join`, both required, errors via `map_error`). convert.rs `apply_details` fills: description = HTML via rustypipe `ToHtml` (links left as rustypipe produces — rewrite to proxy deferred, Piped-Backend does not rewrite them either; Piped frontend purifies client-side), likes (like_count, else -1), uploaded (publish epoch ms, else -1), upload_date (RFC 3339 via `date.format(&Rfc3339)`, else publish_date_txt, else None), uploader_verified (`Verification::verified()`), uploader_subscriber_count (else -1), uploader_avatar (best channel avatar); details' channel name/id preferred over player's. `stream_item_from_video_item` fills related_streams from recommended page 1 (url `/watch?v=`, type `stream`, uploaded_date = textual); `chapter_from` fills chapters (image = best thumbnail, start = seconds). Unit tests for both (JSON-built). Ignored network test asserts description/likes/uploaded/uploadDate/avatar/related; sample dQw4w9WgXcQ: title "Rick Astley - Never Gonna Give You Up (Official Video) (4K Remaster)", likes 19491920, uploaded 1256428800000, uploadDate 2009-10-25T00:00:00Z, avatar present, related 20, chapters 0. Workspace dep `time 0.3` (formatting); time 0.3.55 has NO `to_rfc3339` method. Still -1/None/empty (not obtainable from rustypipe): dislikes, category, license, visibility, lbry_id, meta_info; proxy_url arrives with phase 2. Older sub-steps (0.1–1.2a) in HISTORY.md.


- 0.1: workspace skeleton + plan (7 crate stubs, PLAN.md inventories, config.example.toml, LICENSE, .gitignore)
- 0.2: plan amended (player/SABR, proxy POST, import/export, account link)
- 1.0 spike: rustypipe source. crates.io 0.11.4 PASS (Ios client, no PO token; ranged GETs 206 on both IDs) → kept. SABR fields (serverAbrStreamingUrl / ustreamerConfig) NOT in 0.11.4 nor codeberg main (rev c93bafd8, 2026-08-03) → local patch is a separate sub-step before 5.x. Files: crates/extractor/examples/stream_check.rs, workspace deps (rustypipe/tokio/reqwest), resolver 3.
- 1.1: crates/model serde types for GET /streams/{videoId}. 7 structs mirroring the backend Java obj classes (Streams 30, PipedStream 20, Subtitle 5, StreamItem 14 incl. ContentItem.url, ChapterSegment 3, PreviewFrames 7, MetaInfo 4). Jackson writes nulls, no naming strategy → plain camelCase, no skip_serializing_if. StreamItem.type → r#type + #[serde(rename)]. 8 tests: exact key sets + round-trip. serde 1.0.229 / serde_json 1.0.154 as workspace deps. No SABR fields yet.
- 1.2a.1: Piped-Backend-compatible stream values in convert.rs: `split_mime` (base type + `codecs="..."` param, unit-tested); mimeType = base only; codec = full codecs value (fallback: short enum name); format strings MPEG_4/WEBM/v3GPP (video), M4A/WEBMA/WEBMA_OPUS (audio, Opus only for WEBMA_OPUS); audio quality `"{n} kbps"` from average_bitrate; audioTrackType Java names ORIGINAL/DUBBED/DUBBED(=DubbedAuto)/DESCRIPTIVE, else None; range helpers take `Option<&Range<u32>>`. Network test asserts mime has no `;`, codec non-empty, itag-140 mp4a.* + M4A.
- 1.2a: crates/extractor: `Extractor` trait (RPITIT `streams(&self, &VideoId) -> Result<Streams, ExtractError>`), `ExtractError` (thiserror: NotFound / Unavailable{reason} / Upstream(#[from] rustypipe Error)), `RustyPipeExtractor::new(storage_dir)` mapping ONLY `query().player(id)` via pure fns in convert.rs (7 unit tests). Mapping: format names MP4/WEBMA/3GP, M4A/WEBMA_OPUS; codecs avc1/vp9/av01/mp4a/opus; track types kebab-case; videoOnly streams first; bitrate bits/s; ranges i32 (-1 if None); mime verbatim. model: `VideoId` newtype (try_new/FromStr, 11 chars [A-Za-z0-9_-], thiserror); `uploaded` documented epoch-ms, json tests use ms. 1 ignored network test (dQw4w9WgXcQ) passes. thiserror 2.0.21 workspace dep.

- 2.1: crates/proxy — GET /videoplayback passthrough with Range. Files: proxy_config.rs (ProxyConfig + default googlevideo.com allowlist), cors.rs (cors_headers), proxy_error.rs (ProxyError + IntoResponse 400/502), upstream_url.rs (host allowlist incl. subdomain, URL build), byte_range.rs (Range header FromStr + to_query_value), video_playback.rs (router, preflight, handler). Raw `Request` extractor: query parsed manually (query_pairs) to keep duplicates/order; no client headers forwarded; UA = Firefox, `c=ANDROID` → piped-proxy's ANDROID_UA. Range: client Range + no `range` param → `range=START-END` (open end via clen); unparseable → Range header forwarded upstream. 200 + Range + clen → 206 + Content-Range (end clamped to clen-1). 8 response headers copied back, CORS added. Live test (ignored) dQw4w9WgXcQ audio itag 140: 206, 1024 bytes, CORS *.
- chore: trimmed PROGRESS.md (Done entries moved to HISTORY.md verbatim); tightened AGENTS.md session rules.

- 3.6d: park known-broken playlists-tab live checks (2 tests `known_broken`, standard checks skip them); PLAN.md "Known issues".
- 3.5: API search/nextpage/suggestions routes, proxied thumbnails; `From<ExtractError>` in api_error.
- 3.6r2: split search_convert.rs (420) into search_convert/; fn 25 / #[test] 11, per-binary counts (146) unchanged.
- 3.6r3: tests-only cuts: channel_convert/ (150+173, fn 18 / #[test] 7), stream_urls/ (112+211, fn 14 / #[test] 6); counts (146) unchanged.
- 3.6a: channel inventory (PLAN.md "Inventory: channel") + channel JSON types (model); AGENTS.md "re-run after last edit" line.
- 3.6b: extractor channel methods + BadTabData (→400 "invalid data"); unit tests channel_convert.rs, live tests live_channel.rs.
- 3.6r1: split convert.rs (704) into convert/ (7 files, tests.rs 388); fn 33 / #[test] 12, per-binary counts (146) unchanged.
- PLAN.md: decisions of 2026-11-04 recorded

## Archived from PROGRESS.md (3.9b)

- 3.7c: stale-if-error: per-method stale moka caches (`stale.rs` `fetch_or_stale`), `*_stale_ttl` on `CacheConfig` (streams 5h30m, others 24h); caches built in `cache_build.rs`.
- 3.8a: `Playlist` model + extractor playlist/playlist_next (playlist_convert, cache+rate layers); `ChannelPage`→`StreamsPage` rename; all 3 playlist live tests parked known_broken (rustypipe upstream).

## Archived from PROGRESS.md (3.11a)

- 3.7b: rate-limit + circuit-breaker layer (governor 0.10.4): `RateLimitedExtractor` (rate+burst, `Semaphore` cap, breaker doubles backoff capped at max); `Throttled` → 503 "throttled".

## Archived from PROGRESS.md (3.11b)

- 3.8p: vendor rustypipe 0.11.4 + patch (playlist fallback, playlists-tab rename, continuationItemViewModel token); live tests un-parked and pass; playlist test data → PLbZIPy20-1pN7mqjckepWF78ndb6ci_qi.

## Archived from PROGRESS.md (3.7d1)

- 3.11b: relay routes /sponsors/{videoId} + /dearrow (thumbnail rewrite via per-call closure from ApiState, no global) + /trending stub; relay `dearrow()` rewrite param now generic `F: Fn(&str) -> String`; 12 route tests + 2 live.

## Archived from PROGRESS.md (3.7d2)

- 3.8b: playlist routes GET /playlists/{id} + GET /nextpage/playlists/{id} (UUID ids → 404); api/playlist.rs; stub + live tests; images proxied.
- 3.7d2: [cache]/[rate_limit]/[relay] TOML sections (flat cache_section.rs; *_secs→Duration); main.rs wiring; config.example.toml; 12 unit tests.
- 3.5.1d: /search + /nextpage/search wire music filters (music_search kind; nextpage search_next → BadNextPage → music_search_next fallback); proxied items; 5 route tests + 1 live (aespa music_albums).
- 3.5.1b: wire music search — Extractor music_search/music_search_next + all implementors; music_search_fetch.rs; music next-page token (cross-reject, BadNextPage); unit ×5 + 3 live (aespa).
- 4.2: crates/auth — argon2id hash/verify (OnceLock dummy hash), 32-byte hex session tokens + sha256, username/password validators; 16 unit tests ok.

## Archived from PROGRESS.md (4b-1)

- 4a-4: watch history — watch_history table (bigint, one row per user+video upsert, position clamped to 0..=duration); 6 routes /x/history GET+POST+DELETE, /x/history/settings GET+PUT, /x/history/{videoId} DELETE; per-user switch (default on, no-op when off); pure unit tests + no-db 404 + 6 ignored DB route tests + ignored db round trip; all checks green.

## Archived from PROGRESS.md (4b-2-b)

- 4a-2: feed routes — /feed, /feed/rss + unauth json/rss (GET list or POST); moka 15 min cache per channel, conc 6, 4 s timeout; Cache-Control private/s-maxage=120; hand-built Atom + escaping; 17 tests (4 ignored).
- 4a-1: subscriptions — db table + 7 routes (auth 404 w/o db, caps 10000/500) + lazy resolver (conc 4, 3 s, id fallback), name sort; shared test helper common/accounts.rs; 15 route tests (10 ignored).
- 4.3d: account route errors carry the readable text in both error and message — ApiError.user_facing builder; legacy JSON unit test + plain no-db route test + both-field assertions on 2 ignored tests.

## Archived from PROGRESS.md (4b-2-c)

- 4a-3: user playlists — playlists + playlist_videos tables (dense positions, renumber in one tx); 9 /user/playlists routes + /import/playlist (object or array body, bare/youtu.be/watch URLs); public GET /playlists/{uuid} + nextpage (unauth, uploader = owner); add snapshot conc 6/4 s, title falls back to id; 16 unit + 8 route tests (6 ignored).

## Archived from PROGRESS.md (4b-2-e1)

- 4b-2-a1: migration 20261109000004 (v1 sync extensions), playlists_v1.rs (V1Playlist/V1Video, 6 fns reusing remove_playlist_video_at), bookmarks.rs (Bookmark + 4 fns), 9 ignored db tests.

## Archived from PROGRESS.md (4b-2-d)

- 4b-1: LibreTube sync API part 1 — /meta, /v1/account/* (register/login/delete), /v1/subscriptions[/], /v1/subscriptions/groups/*; db groups layer; shared account helpers; tests in crates/server/tests/ltsync_routes.rs.

## Archived from PROGRESS.md (4b-2-e2)

- 4b-2-a2: history_v1.rs (WatchV1; upsert_watch_v1/update_watch_meta_v1/get_watch_v1/list_watch_v1, reuses clamp_position, legacy rows read via COALESCE), 9 ignored db tests; list_playlists_v1 ordering aligned to list_playlists (created_at ASC).

## Archived from PROGRESS.md (4c-2)

- 4b-2-c: v1 watch_history routes (PUT upsert respects history switch, PATCH/GET/DELETE {videoId}, GET list page/state, DELETE all); reuses Lt* types + valid_video_ids from playlists.rs; 7 unit + 1 live + 11 ignored route tests.

## Archived from PROGRESS.md (4c-4a)

- 4c-1: playlist_prefs table (playlist_id text, service default 'youtube', PK user/service/playlist_id) + list/get/set/delete db fns + delete_playlist removes the own playlist's pref (rows_affected guard); 6 ignored db tests.

## Archived from PROGRESS.md (4c-4d-2)

- 4c-3b: optional Postgres L2 behind CachedExtractor (stream/channel/channel_by_name/playlist): fresh on L1 miss, 7-day stale fallback on Upstream/Throttled, silent swallow; 12 unit + 1 ignored db test.

## Archived from PROGRESS.md (4c-4e-1)

- 4c-3c: periodic metadata cache cleanup — cache_sweep.rs (sweep_once silent 0-on-error, spawn_cache_sweep: immediate + every 6 h, MissedTickBehavior::Delay) started in main.rs only when db Some; PERSISTENT_MAX_AGE_SECS aliased pub in extractor (pub(super) not re-exportable); sqlx added as server dev-dep (owner ruling) for raw backdate UPDATEs; 2 unit + 3 ignored db tests.

## Archived from PROGRESS.md (4c-4e-2)

- 4c-4b: feed_items fns in feed_store.rs: upsert_feed_items (1 tx, ON CONFLICT update + trim newest 50, >200 InvalidInput), list_feed_video_ids, latest_feed_items (per-channel rank, clamp 1..=100, >500 InvalidInput), delete_feed_items_older_than; re-exports; 9 ignored db tests.

## Archived from PROGRESS.md (4d-3a)

- 4c-4d-2a: shared_arc.rs — `impl<E: Extractor + Send + Sync + 'static> Extractor for Arc<E>`, all 14 methods pure delegation to (**self); 3 unit tests (delegation counters, Arc clones share one counter, usable as generic E).

## Archived from PROGRESS.md (5b)

- 4-review-5: stored feed for >500 subs (stored_channel_items chunks recently_refreshed_channel_ids ≤500 ids, input order, no dups, db error -> None) + CLAIM_LEASE_SECS 900 + pure lease test; ignored route test 600 channels; 1-line db re-export.

## Archived from PROGRESS.md (4d-3b)

- 4c-4d-2: feed_refresh_loop.rs — maintain_once (ensure state for subscribed, delete unsubscribed state, 30-day retention prune), refresh_once (claim 50 due, ≤4 concurrent, 60 s per-channel timeout, always finish), spawn_feed_refresh (60 s tick, maintenance every 10th tick) started in main.rs only when db present; 8 ignored db tests.
- 4c-4e-1: feed_store.rs — recently_refreshed_channel_ids(pool, ids, max_age_secs): channels with a youtube channel_feed_state row refreshed within max_age_secs (age compared in SQL), ASC order, empty/non-positive age -> empty, >500 -> InvalidInput; re-export; 2 ignored db tests.

## Archived from PROGRESS.md (4-review-5)

- 4-review-1: review fixes — csv_field quotes CR + defuses =,+,-,@,tab,CR with ' ; record-based CSV import (quote state across lines, "" escapes, unterminated quote safe) ; login_limit elapsed_since (checked_duration_since) ; 7 unit tests.

## Archived from PROGRESS.md (4d-3b)

- 4d-3b: /x/import/subscriptions + /x/export/subscriptions routes (auto-detect import incl. FreeTube .db; piped/newpipe/freetube/takeout export; override flag; 404 no-db); 12 ignored + 1 route tests.

## Archived from PROGRESS.md (5c-1)

- 4c-4e-2: api feed_stored.rs — authenticated /feed + /feed/rss serve stored items of channels refreshed ≤24 h, unserved channels live, full live on db error; unauth + no-db unchanged; 4 unit + 5 ignored route tests.
- 4c-4e-1: feed_store.rs — recently_refreshed_channel_ids(pool, ids, max_age_secs): channels with a youtube channel_feed_state row refreshed within max_age_secs (age compared in SQL), ASC order, empty/non-positive age -> empty, >500 -> InvalidInput; re-export; 2 ignored db tests.

## Archived from PROGRESS.md (5c-2)

- 4d-2: login_limit.rs (PeerAddr extractor, public-addr filter, bounded map) wired in accounts.rs login/register; 9 unit + 6 ignored route tests.

## Archived from PROGRESS.md (5c-3)

- 4d-3a: sub_formats.rs — pure import/export: auto-detect plain id list / Piped / NewPipe / FreeTube (JSON or .db) / Takeout CSV; export in 4 formats; ≤2 MB, ≤5000 channels, names ≤200; 20 unit tests.

## Archived from PROGRESS.md (5d-1)

- 5c-3: video info page — /ui/watch full page + /ui/watch/comments + /ui/watch/replies htmx fragments, 400/404/502 friendly pages, 1500-char description with <details>, chapters + related cards; 11 unit + 10 no-db route tests

## Archived from PROGRESS.md (5d-2a)

- 5a: cookie session login for /ui (login, logout, session, CSRF, headers)

## Archived from PROGRESS.md (5d-2a-fix)

- 5b: web crate skeleton — maud layout, login + home pages, embedded dark-first CSS (?v= hash caching), safe_href item card; 12 unit + 5 route tests; Topcoat rejected after spike

## Archived from PROGRESS.md (5d-2b)

- 5c-1: search page — /ui/search + /ui/search/more htmx load-more, vendored htmx 2.0.4 (?v= hash asset), 502 page / swappable fragment errors, q truncation; 12 web unit + 9 no-db route tests

## Archived from PROGRESS.md (5d-5a)

- 5d-2a: server DASH manifest /x/dash/{videoId}.mpd — static on-demand MPD (AdaptationSets by mime+codec, itag dedup, proxied BaseURLs, SegmentBase ranges, bandwidth asc), xml_escape unit-tested; 400 invalid id / missing suffix, 404 live-or-none, 503 throttled; 9 api unit + 7 no-net route + 1 ignored live tests

## Archived from PROGRESS.md (5d-4)

- 5d-5a: hx-boost navigation (body true; login/logout forms false) + ui.js on-demand player loader (shaka/player/player-sb into #player-slot, rpPlayer.init/teardown); tests updated + added
- 5d-1: player island v1 — player.js (native muxed progressive video via /streams) fills #player-slot; quality/subtitles/resume/prefs/shortcuts; hashed /ui/static asset; 6 web unit + 7 no-db route tests

## Archived from PROGRESS.md (5e-1)

- 5d-3: SABR canary live test (live_sabr_canary.rs: 3 stable videos, plain-URL adaptive video + audio w/ valid init/index ranges, max height >= 720, sabr-url still None, 1 retry on network err) + PLAN 5d-3 owner plan record

## Archived from PROGRESS.md (5f-4)

- 5e-1: /ui/feed (live first, newest, group by channel, load more)

## Archived from PROGRESS.md (5h-1)

- 5e-2: /ui/subscriptions page + CSRF subscribe/unsubscribe forms on channel pages (mutate order db→size→origin→session→csrf→id→core; 7 unit + 4 non-ignored / 7 ignored route tests; .sub-*/.channel-sub CSS)

## Archived from PROGRESS.md (5i-2)

- 5f-2: unify no-database page on /ui (not_enabled_page in web pages.rs; home/login/feed/feed-more/subscriptions/subscribe/unsubscribe/export/import no-db 404s HTML; 2 tests converted, 3 added)

## Archived from PROGRESS.md (5i-1)

- 4c-5: fix worker stack overflow — 8 MiB worker stack + boxed futures (extractor/api/web); ignored binary_smoke test FAIL on HEAD, pass post-fix; db smoke ok; playlist 502 dead id
