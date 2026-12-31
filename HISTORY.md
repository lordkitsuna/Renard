# rustpiped — history (archived from PROGRESS.md)

- cleanup-3: file-size splits, pure moves — crates/api/src/subscriptions.rs (545) → thin parent + subscriptions/{types, resolve, handlers, html}.rs (pub(crate) fields on shared serde types, cfg(test) re-exports for the two body parsers); sources/src/twitch.rs (1161, tests were inline) → parent (Source impl + parse_login) + twitch/{usher, status}.rs + twitch/tests.rs, inline mod tests unwrapped one level. player.js: the prescribed mini-player split already exists (5f-1 → player-mini.js); the rest is one stateful IIFE, not splittable as a pure move; chat.js live/replay share all render state — left whole.

- api-keys: api_keys table (bigserial id, user FK ON DELETE CASCADE, key_hash bytea unique, prefix, created_at, last_used_at); key = "rpk_" + 32 random bytes hex, shown once, sha256 stored; authenticate() gained AuthSource (Session|Key), authenticate_session() refuses keys (logout, /user/delete, /v1/account/delete, /x/api-keys*); inbound limiter ClientKey::ApiKey(sha256 hex) = own bucket; /x/api-keys GET/POST/DELETE cap 20 (409), 204 revoke, other users' id 404; /ui/settings page + key section (create form show-once, revoke forms, CSRF like other web forms); extensions "apiKeys"
- sources-2b2b: Twitch live poller (crates/server/src/twitch_live_loop.rs, 120 s tick, poll_once generic over Source for stub tests; any error keeps last stored state, missing answer falls back to stored row, same started_ms reuses the feed item); migration twitch_live (row exists only while live); one feed item per stream (service twitch, video_id live-{started_ms}, uploaded_ms=started_ms, ON CONFLICT DO NOTHING); /x/feed twitch items carry kind "live" + live/viewers/startedMs (viewers null when offline); GET /x/live reads only twitch_live (viewers DESC, auth like other /x routes); `live` extension in /config; web "Live now" strip atop /ui/feed + LIVE badge on /ui/subscriptions rows; Piped /feed, /subscriptions, /feed/rss, export stay YouTube-only
- sources-2b1: /x/feed (discovered_at order, opaque `micros.service.id` cursor, since, channels=youtube:id filter, limit 1..=200), /x/streams/{service}/{id} (youtube, kind video/upcoming/live), /x/subscriptions (availability incl. gone badge); migration 20261121000001_feed_discovered_at; fixes: decode_cursor micros×1_000 (was ×1_000_000), subscribe test helper uses JSON 200 response
- sources-1: crates/sources crate (Source trait, SourceError, YouTubeSource over shared Extractor) + model::source types (Service, Item, ItemKind, ChannelRef, LiveStatus, Playback); 13 unit tests; unused yet

- x-hls-fix: master audio renditions point at real playlists `URI="{public_url}/x/hls/{id}/{audio-itag}.m3u8"` (hls_media now accepts a video or AAC audio itag; the proxied fallback stays AAC-only); `AUTOSELECT=YES`; sidx `first_offset` is no longer added to the media base twice (parser folds it into the first offset, base = index_end+1). Tests: master audio line + AUTOSELECT assertions, unit `media_playlist_counts_first_offset_once`, net test fetches the default audio playlist.
- dead-channels: deleted channels/playlists → NotFound (deleted playlist 404 not 502); refresher gone_count/gone_since backoff, 24 h at 3+ strikes, reset on success; "Unavailable" badge on subscriptions; playlist RSS links absolute on public URL

- cleanup-1: RSS playlist link + atom entry link/id absolute on public base; deleted playlist 400 → 404 (extractor playlist path only); /c success Cache-Control public max-age=600; expired-session sweep + 50/user cap on create; player.js var → const/let

## Archived from PROGRESS.md (7b)

- 7b: GET /rss/playlists/{id} -> RSS 2.0 feed (rss_playlist_feed in feed_rss.rs, reuses escape_xml); atom+xml type, public s-maxage=600, feed link from public_url_proxy_base, blank id 400, not-found 404. /clips/{id} NOT built (vendored extractor can't resolve clip ids; PLAN Known gaps).

## Archived from PROGRESS.md (x-hls)

- x-hls: /x/hls/{id}.m3u8 master (H.264-only variants with BANDWIDTH/RESOLUTION/CODECS/FRAME-RATE/AUDIO, one AAC EXT-X-MEDIA group default=highest bitrate, ?maxHeight=N, no-H.264 -> 404) + /x/hls/{id}/{itag}.m3u8 byte-range media playlists (EXT-X-VERSION:7, VOD, EXT-X-MAP BYTERANGE, EXTINF+EXT-X-BYTERANGE per sidx reference, ENDLIST); pure sidx v0/v1 parser crates/api/src/hls/sidx.rs (hand-built unit tests), moka cache 4 h, the shared proxy::client (built per cache miss) fetches the sidx byte range; live video -> 307 to the proxied HLS URL; extension "hls" in /config
- x-hls tests: 9 unit (master/byte-range builders + sidx parser) + 10 route (content type/cache, maxHeight, no-H.264 404, invalid id 400, live 307, media 404/400) + 1 ignored net (real video dQw4w9WgXcQ)

## Archived from PROGRESS.md (sources-1)

- cleanup-2: no #[allow] in product code (expect(dead_code)/expect(too_many_arguments) instead), 5× mod.rs → named modules, split playlists + ltsync + web_session (subscriptions skipped)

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

## Archived PLAN.md content (2026-11-18 docs overhaul)

Phase notes, the original decision lists and the per-step "as built" logs, moved
verbatim out of PLAN.md. Current decisions: docs/DECISIONS.md. Reference tables:
docs/inventory/. Headings below are demoted by one level.

## Architecture

Single binary `rustpiped` + PostgreSQL (the only external service).

- `crates/model` — API JSON types (serde), no I/O.
- `crates/extractor` — `Extractor` trait + rustypipe impl (PO tokens via rustypipe-botguard).
- `crates/db` — sqlx pool, embedded migrations, runtime queries.
- `crates/api` — axum JSON handlers (the Piped-compatible public API).
- `crates/proxy` — stream/image proxy replacing piped-proxy.
- `crates/web` — maud server-rendered pages + embedded static assets.
- `crates/server` — the `rustpiped` binary: config, wiring, startup.

## Decisions

- Single binary + PostgreSQL is the only external service. No Docker required. One TOML config file with env-var overrides (`RUSTPIPED_<SECTION>_<KEY>`).
- Piped's public JSON API stays compatible (Inventory: API below is the contract), so LibreTube/Yattee can connect. (Phase 6.1 old-Piped-database import dropped by owner 2026-11-15: API compatibility only.)
- Compatibility target: clients such as LibreTube using our API and proxy (Piped JSON shapes and routes, and proxy URLs of the form {proxy}{path}?{query}&host={host}, unsigned when no hash secret is set). Interop with a legacy Piped backend/frontend/proxy is NOT a goal; Piped internals are a reference, not a spec.
- YouTube extraction: the rustypipe crate behind our own `Extractor` trait (phase 1). PO tokens via rustypipe-botguard.
- Frontend: server-rendered HTML with maud, served by axum. Static assets embedded in the binary.
- Player: native `<video>` + vendored shaka-player + vendored googlevideo SabrStreamingAdapter (LuanRT/googlevideo; check license), embedded in the web crate. Source order: DASH → SABR → HLS (live). Server supplies the DASH manifest, and for SABR: `serverAbrStreamingUrl`, `ustreamerConfig`, format list, and a PO-token mint endpoint. No-JS fallback = muxed 360p stream. Keep player JS in its own module.
- Proxy (replaces piped-proxy): GET with Range for streams and images, plus streamed POST passthrough for SABR/UMP requests. Host allowlist like piped-proxy.
- `/streams` may gain OPTIONAL extra fields (e.g. for SABR); never change or remove existing Piped fields.
- rustypipe source: crates.io 0.11.4 (spike 1.0 PASS, Ios client, 206s). SABR fields (serverAbrStreamingUrl / ustreamerConfig) NOT exposed by 0.11.4 nor codeberg main (rev c93bafd8, 2026-08-03): need a local patch, separate sub-step before 5.x. botguard NOT needed (Ios/Tv clients take no PO token). rustypipe-botguard remains the allowed companion binary if a PO-token client is ever used.
- sqlx with Postgres, runtime queries only (`sqlx::query_as::<_, T>()` + `FromRow`, never the `query!` macros), migrations embedded with `sqlx::migrate!`.
- Workspace: edition 2024, `license = "AGPL-3.0-or-later"`, shared versions in `[workspace.dependencies]`.
- Trending dropped (YouTube removed it 2025-07-21); /trending returns [] for legacy clients; fork removes the tab.
- Per-playlist "Don't remember positions" (user's LibreTube fork 65d08142d): while playing from a flagged playlist, neither save nor restore watch positions (incl. auto-advance/shuffle). Phase 4: per-user table playlist_prefs(user_id, service, playlist_id, remember_positions); anonymous = browser storage; expose via /x/playlist-prefs for the fork; delete the row when an own playlist is deleted. The table stores playlist_id as text (own uuid string or external id) and the row is removed when an own playlist is deleted.
- Registration is controlled by a config flag, default OFF; the first account is created through a one-time setup step.
- Sessions: random opaque tokens stored HASHED (sha256) in Postgres with expiry and revocation; no JWT. Passwords: argon2id (4.2).
- No import of any existing Piped database: own schema; only the HTTP API stays Piped-compatible.
- Watch history is stored only for logged-in users, tied to the account, ON by default with a per-user switch to turn it off.
- Every per-user content table carries a `service` text column (default 'youtube') for later Twitch support.
- Tests that need Postgres are tagged `#[ignore = "requires test database"]` and run in the ignored run; the URL comes from the gitignored file `.agent-db-url` in the repo root (never edited, printed or copied by the agent).
- db schema v1 (4.1): `users` (id uuid pk, username text unique-ci, password_hash, is_admin, history_enabled default true, created_at) + `sessions` (id uuid pk, user_id fk cascade, token_hash bytea unique, created_at, expires_at, last_used_at). Runtime queries only; `TestDb` helper creates a throwaway `t_<hex>` schema per test.
- Passwords: argon2id via the RustCrypto `argon2` crate, default params (m=19456 KiB, t=2, p=1), PHC string stored in users.password_hash. Hashing is CPU-bound: callers run it in spawn_blocking.
- Session tokens: 32 random bytes from the OS, hex-encoded (64 chars) as the bearer token; only sha256(token bytes) is stored (sessions.token_hash).
- Unknown-user logins still run one dummy verification to keep timing similar.
- Accounts are optional: `[db] database_url` is unset by default; with no URL the server runs exactly as before and account routes (added in 4.3b) answer 404 with the Piped-style error body `{"error":"Accounts are not enabled on this instance."}`.
- New config keys: `[db] database_url` (string, optional, secret: never logged, never in Debug output), `[db] max_connections` (default 10), `[accounts] registration_enabled` (default false), `[accounts] session_ttl_days` (default 90); validation rejects `max_connections` outside 1..=100 and `session_ttl_days` outside 1..=3650.
- The database URL is read from the normal config sources only (file/env as the existing config loader already does); nothing in the repo ever contains a real URL, and startup error messages never contain it.

## Phases

Each sub-step fits one session.

### 1 — model + extractor (first vertical slice: /streams/{id})
- 1.0 spike: rustypipe crates.io 0.11.4 vs codeberg main (git dep): does it return playable streams today, and does it expose serverAbrStreamingUrl / ustreamerConfig / SABR formats? Decide: crates.io, git dep, or local patch. No production code.
- 1.1 crates/model: StreamInfo + stream/format/subtitle types for /streams/{id}; deps serde, serde_json, thiserror.
- 1.2 crates/extractor: async `Extractor` trait + rustypipe impl, PO tokens via rustypipe-botguard.
- 1.3 end-to-end test: /streams/{videoId} from rustypipe into the model (network test, gated).

### 2 — proxy
- 2.1 videoplayback fetch + passthrough (range/host; 200→206 range correction).
- 2.2 image proxy.
- 2.3 DASH/HLS manifest rewriting (localize_url).
- 2.4 allowlist + header policy (8 domains, filtered header forwarding, CORS, qhash).
- 2.5 streamed POST passthrough for SABR/UMP (client body forwarded, not buffered).

### 3 — server + public API
- 3.0 inventory: every route in Piped-Backend ServerLauncher.java (method, path, auth, handler, response type), docs only.
- 3.1 crates/server: TOML config + TCP/Unix listen + /healthcheck + proxy under /proxy.
  - [done] config `listen`: `host:port` or `unix:/path/to.sock` (axum serve on a tokio UnixListener; socket permissions configurable via `socket_mode`); TOML only, no env overrides; stale socket file removed on bind, refused if the path is not a socket.
  - [done] reqwest `http2`: the default features of reqwest 0.12.28 in [workspace.dependencies] already include http2 (no `default-features = false`); nothing to add (upstream HTTP/2 to googlevideo).
  - [done] `/healthcheck` + proxy mounted under `/proxy` (PROXY_PART = `{public_url}/proxy` for API responses later); no `/version` (not needed).
  - [done] shutdown on SIGTERM too (systemd); previously Ctrl-C (SIGINT) only.
  - [done] `public_url` config + `PublicUrl` (http/https, no query/fragment/trailing slash, `proxy_base()` = URL + `/proxy`).
  - [done] `proxy::proxied_url(proxy_base, original, hash_secret)`: https-only, appends `host` (+ `qhash` when a secret is set), query order/encoding kept.
  - [done] GET /config (api crate `ConfigResponse`: Piped's `configResponse` field set; imageProxyUrl = proxy base, unsupported URLs null, `registrationDisabled` true, `countries` null).
  - docs: nginx example: `proxy_pass http://unix:/run/rustpiped/rustpiped.sock;`, upstream `keepalive 32;`, `proxy_http_version 1.1;`, `proxy_set_header Connection "";`, `proxy_buffering off;` on proxy routes; HTTP/3/QUIC is terminated by nginx/Caddy.
- [done] 3.3 GET /streams/{videoId} with every URL field proxied via `proxy::proxied_url` (fields: find with rg in crates/model), Piped error JSON on failure.
- 3.4 search + suggestions.
  - [done] 3.4a crates/model search JSON types (`SearchResult`, untagged `ContentItem`, `ChannelItem`, `PlaylistItem`, `SearchFilter`).
  - [done] 3.4b extractor search/next/suggestions (`search`/`search_next`/`suggestions` on `Extractor`, rustypipe `search_filter`/`continuation`/`search_suggestion`, `search_convert` + next-page token; music filters return empty until 3.5.1).
- [done] 3.5 API routes (search + suggestions): GET /search, GET /nextpage/search, GET /suggestions, every item's image proxied via `proxy_content_item`; Piped error messages; `From<ExtractError>` in api_error.
  - 3.5.1 music search (rustypipe `music_search_*`).
    - Note (3.5.1p, music album playlist ID patch): Piped/LibreTube open
      albums as `/playlist?list=<playlist id>`, so album search items must
      carry the album's playlist ID (`OLAK5uy_...`), which rustypipe's
      `AlbumItem` lacks (it only has the browse ID `MPREb_...`). Patch the
      vendored rustypipe: `model/mod.rs` `AlbumItem` gains
      `pub playlist_id: Option<String>` (last field); `client/response/
      music_item.rs` `ListMusicItem` gains `overlay` (serde default +
      `DefaultOnError`) mapped from
      `overlay.musicItemThumbnailOverlayRenderer.content.
      musicPlayButtonRenderer.playNavigationEndpoint.watchPlaylistEndpoint.
      playlistId` (reusing existing `WatchPlaylistEndpoint`); the album
      branch of `map_list_item` fills it, all other `AlbumItem` sites
      pass `None`. Verified against 0.11.4 `testfiles/music_search/
      albums.json` (all 20 album items have it).
    - 3.5.1a music search inventory (verified against rustypipe 0.11.4 + Piped-Backend):
      - rustypipe: `query.music_search_tracks/videos(q)` -> `MusicSearchResult<TrackItem>`;
        `music_search_albums(q)` -> `MusicSearchResult<AlbumItem>`; `music_search_artists(q)`
        -> `MusicSearchResult<ArtistItem>`; `music_search_playlists(q, community=false)` ->
        `MusicSearchResult<MusicPlaylistItem>`; next page
        `query.continuation::<T,_>(ctoken, ContinuationEndpoint::MusicSearch, visitor_data)`;
        `MusicSearchResult { items: Paginator<T>, corrected_query: Option<String> }`.
      - Piped passes the filter straight to NewPipeExtractor; items come out as the normal
        search item types: music_songs/music_videos -> stream item (url `/watch?v=<id>`, title
        = name, thumbnail = best cover, uploaderName = FIRST artist's name, uploaderUrl =
        `/channel/<that artist's id>` or null, avatar null, uploadedDate null,
        shortDescription null, duration seconds or -1, views: -1 songs / count or -1 videos,
        uploaded -1, uploaderVerified false, isShort false); music_albums -> playlist item
        (url `/playlist?list=<album playlist_id OLAK5uy_...>`, albums WITHOUT a playlist_id
        SKIPPED, thumbnail, uploader = first artist or null, uploaderVerified false, videos -1);
        music_playlists -> playlist item (url `/playlist?list=<id>`, thumbnail, uploader =
        channel name/id or null, uploaderVerified false, videos = track_count or -1);
        music_artists -> channel item (url `/channel/<id>`, thumbnail = best avatar,
        description null, subscribers = subscriber_count or -1, videos -1, verified true).
     - Note (3.5.1b, music search wiring): Extractor +2 RPITIT methods
       `music_search(query, MusicSearchKind)` / `music_search_next(nextpage)` on every
       implementor (cache + rate wrappers delegate directly, no music cache key yet);
       `music_search_fetch.rs` per-kind arms over rustypipe `music_search_*` +
       `continuation(MusicSearch, visitor_data)`, reusing the 3.5.1a converters; `NextPage`
       gains a music token (`kind` filter string, cross-rejected both ways with the
       normal search token, unknown/garbled → `ExtractError::BadNextPage`). Unit:
       next_page round-trip ×5 kinds ±visitor_data + cross-reject. Live (ignored): songs
       "aespa" ≥5 all `/watch?v=`, albums ≥5 ≥half `/playlist?list=OLAK5uy_`, songs
       next page ≥1.
    - [done] 3.5.1c music layer fixes: cache layer now caches music_search/music_search_next (keys music:<filter>:<query> / music:<token>, search TTLs); rate limiter already covered music as of 3.5.1b; map_error moved rusty_pipe_extractor.rs → extract_error.rs; +4 unit tests.
    - [done] 3.5.1d API routes: /search filter music_* → extractor music_search (right kind); /nextpage/search tries search_next, falls back to music_search_next on BadNextPage; proxied items via existing proxy_result; 5 stub tests + 1 ignored live (aespa music_albums → /playlist?list=OLAK5uy_).
- 3.6 channel + channel tabs + nextpage/channel.
  - [done] 3.6a channel inventory ("Inventory: channel (rustypipe 0.11.4)") + channel JSON types (model crate).
  - [done] 3.6b extractor channel methods (from the inventory).
  - [done] 3.6c channel API routes.
- 3.6r* file splits (see "Split method"):
  - [done] 3.6r1 split convert.rs into convert/ (mod.rs 18, details.rs 109, items.rs 34, dates.rs 6, piped_streams.rs 99, format.rs 72, tests.rs 388; fn 33 / #[test] 12 verified).
  - [done] 3.6r2 split search_convert.rs into search_convert/ (mod.rs 16, items.rs 60, next_page.rs 81, results.rs 47, tests.rs 238; fn 25 / #[test] 11 verified).
  - [done] 3.6r3 tests-only cuts: channel_convert.rs into channel_convert/ (mod.rs 150, tests.rs 173; fn 18 / #[test] 7 verified), stream_urls.rs into stream_urls/ (mod.rs 112, tests.rs 211; fn 14 / #[test] 6 verified).
- 3.7 caching + rate-limit decorators (see # Decisions (2026-11-04) -> YouTube politeness).
  - [done] 3.7a in-memory caching layer: `CachedExtractor<E>` decorator (moka 0.12.16 future caches, one per `Extractor` method; TTL + capacity + request coalescing; errors never cached), `CacheConfig` (per-method TTL, 10k entries default); server wraps `RustyPipeExtractor` in it. `ExtractError` gained `Clone` (`Upstream` now `Arc<rustypipe::Error>`).
  - [done] 3.7b rate-limit + backoff decorator: `RateLimitedExtractor<E>` (governor 0.10.4 steady rate + burst via `until_ready`, tokio `Semaphore` concurrency cap, circuit breaker: throttle error opens for `current_backoff` then doubles capped by `backoff_max`, success resets to initial, open → `ExtractError::Throttled` = 503 "throttled" without calling the inner). Server wraps `RustyPipeExtractor` in it before the cache.
  - [done] 3.7c stale-if-error in the cache layer: each method gets a second "stale" moka cache holding the last good value (inserted on every successful fetch); on `Throttled`/`Upstream` the stale value is served, any other error passes through unchanged. Stale TTLs: streams 5 h 30 min (stream links die after ~6 h), all other methods 24 h (`*_stale_ttl` on `CacheConfig`).
  - [done] 3.7d remaining YouTube politeness items: inbound per-IP limits (3.7d3: governor `limit` middleware keyed by peer IP / trusted X-Forwarded-For, separate search quota, 429 + Retry-After, /healthcheck + /proxy exempt, `retain_recent` task), `[limits]`/`[cache]` config sections (3.7d2).
- 3.8 playlists + nextpage.
  - [done] 3.8a model `Playlist` + extractor `playlist`/`playlist_next` (cache + rate-limit layers; `ChannelPage` → `StreamsPage` rename; live tests all parked as known_broken per Known issues, test data PLT2w2oBf1TZKyvY_M6JsASs73m-wjLzH5).
  - [done] 3.8b API routes: GET /playlists/{id}, GET /nextpage/playlists/{id} (UUID ids → 404 "user playlists arrive with accounts" until phase 4).

  **Inventory: playlist (rustypipe 0.11.4, verified by rg)**
  - Client: `RustyPipeQuery::playlist<S: AsRef<str> + Debug>(&self, playlist_id) -> Result<Playlist, Error>` (client/playlist.rs:21, browse "VL{id}").
    NO `playlist_continuation`; next page uses the shared `continuation<T: FromYtItem, S>(ctoken, endpoint, visitor_data) -> Result<Paginator<T>, Error>` (client/pagination.rs:25) with `T = VideoItem`,
    same pattern as `channel_next`.
  - `rustypipe::model::Playlist` (model/mod.rs:605, `#[non_exhaustive]`, no `PartialEq`): `id: String`, `name: String`, `videos: Paginator<VideoItem>`,
    `video_count: u64`, `thumbnail: Vec<Thumbnail>`, `description: Option<RichText>`, `channel: Option<ChannelId>`, `last_update: Option<Date>`,
    `last_update_txt: Option<String>`, `visitor_data: Option<String>`.
  - `ChannelId` (model/mod.rs:631): ONLY `id: String`, `name: String` (no avatar) → `uploaderAvatar` stays `None`.
  - `RichText` → plain text: trait `rustypipe::model::richtext::ToPlaintext`, method `to_plaintext(&self) -> String` (default host https://www.youtube.com) (richtext.rs:114-123).
  - Existing converter helpers: `best_thumbnail(&[Thumbnail]) -> Option<String>`, `stream_item_from_video_item(&VideoItem)`,
    `encode_next(paginator, item_type, fallback_visitor_data)` / `decode_next(...)` (search_convert/next_page.rs); `channel_next` ignores `id` (token carries the endpoint).
- [done] 3.9 comments + nextpage: GET /comments/{videoId}, GET /nextpage/comments/{videoId} (comment thumbnails proxied; replies reuse the nextpage route; Step 0: playlist_convert tests wired + fixtures fixed).
- [dropped] 3.10 trending (YouTube removed it 2025-07-21; /trending returns [], see Decisions).
- [done] 3.11 sponsors + dearrow relays.
- [done] 3.13a RYD relay in /streams: `RydClient` (GET {ryd_url}/votes?videoId=, query form) in api state; `dislikes_from_rating` (likes*(5-rating)/(rating-1), half-away-from-zero) applied after the extractor when dislikes<0 && likes>=0, run concurrently before the extractor await, never fails the route; [relay] ryd_url/ryd_enabled/ryd_timeout_ms.
- fork session (after the rewrite is done): restore Piped mode in LibreTube-AI (revert e7812c76b + abd907390, 3 settings conflicts, mode as a setting, keep proxy URL path prefix).
- 4c-5 worker-stack overflow fix (request handlers abort in debug builds):
  - worker stack 8 MiB (explicit tokio runtime builder with `WORKER_STACK_SIZE` in crates/server/src/main.rs; the 2 MiB default was too small with nested extractor futures, and boxing alone was verified sufficient at 2 MiB, so 8 MiB is margin).
  - extractor layers box their inner futures (`Box::pin` at the call sites of cache_layer.rs / rate_layer.rs / rusty_pipe_extractor.rs) and the api and web request handlers box their nested extractor awaits, so nested poll frames leave the worker stack.
  - new ignored live test crates/server/tests/binary_smoke.rs (runs the real binary and hits /ui/watch, /streams, /x/dash; FAILs on HEAD with IncompleteMessage because the binary aborts, passes post-fix).

### Split method (3.6r* file splits)
- Split a large `convert*.rs` into a directory module: `mod.rs` holds only the module docs, the `mod` declarations and `pub use` re-exports (the crate's API surface), leaf files are produced by whole line-range cuts at top-level item boundaries (each fn keeps its `///` docs, never cut inside an item).
- Unit tests move whole to a sibling `tests.rs` (de-indented; `#[cfg(test)] mod tests;` in `mod.rs`); each leaf file gets only the imports it actually uses.
- Visibility and imports are changed only in response to compiler errors (cross-module calls via module paths per STYLE.md).
- Verify nothing lost: fn and `#[test]` counts summed over the split files equal the pre-split counts; standard checks green with per-binary test counts unchanged.

### 4 — db + accounts
- [done] 4.1 crates/db: pool + migrations (port the liquibase schema), users.
- [done] 4.2 register/login/logout + session auth.
- [done] 4.3 subscriptions: /user/subscriptions + local (unauthenticated) subscriptions.
- [done] 4.4 /feed + background refresh thread.
- [done] 4.5 user playlists: CRUD + add/remove videos.
- [done] 4.6 cleanup timers: feed retention (30-day prune in maintain_once); orphaned playlist entries — no FK orphans possible (all child tables cascade); remaining idea: purge playlist entries whose video disappeared upstream needs an extractor probe, deferred.
- [done] 4.7a subscription import/export formats (Google Takeout, NewPipe, Piped formats; Inventory: config & jobs).
  Supported import formats (auto-detected): plain id list (JSON array of channel-id/url strings or objects with url/id), Piped export ({"subscriptions": [...]}), NewPipe ({"channels": [...]}), FreeTube (JSON or .db CSV lines), Google Takeout CSV (channel url column, with fallback). Export formats: Piped, NewPipe, FreeTube, Takeout CSV. Limits: ≤2 MB body, ≤5000 channels, names ≤200 chars.
- [done] 4.7b subscription import/export routes (as built). `POST /x/import/subscriptions` (auth, raw file body, `override` flag with the same semantics as /import) auto-detects plain id list, Piped, NewPipe, FreeTube (JSON or .db) and Google Takeout CSV, applies the parsed channel ids through the same database operation as the old /import (unchanged), and responds `{"imported": <rows applied>, "skipped": <invalid/over-cap entries>, "format": "plainIds|pipedOrNewPipe|freeTubeJson|freeTubeDb|takeoutCsv"}`; empty/unrecognized/malformed bodies are 400 with a fixed message, oversize (>2 MB) bodies 400/413. `GET /x/export/subscriptions?format=piped|newpipe|freetube|takeout` (piped default; unknown format 400) lists the user's subscriptions and serves them as an attachment download with format-specific Content-Type and filename; the display name is the stored channel name, falling back to the channel id when unknown. Both routes are 404 "Accounts are not enabled on this instance." without a database. The old /import route is unchanged.
- [done] 4d-2 login rate limiting (per account name and per client address; additive 429, existing success/error shapes unchanged).

### 5 — web frontend
Decisions (owner, 2026-11-11):
1. Rendering: server-rendered HTML from the axum server (module in the web crate) with htmx; a small JS island only for the player and a persistent mini-player. No WASM SPA. Topcoat: a time-boxed spike for templating only; adopt only if clearly better, otherwise plain Rust templates.
2. Features in the first UI: browse and watch (search, channel pages, video page with player and comments); accounts, subscriptions and feed, including subscription import/export UI over /x/import/subscriptions and /x/export/subscriptions. Playlists, history and an admin page are later.
3. Auth UX: login form with an HttpOnly, SameSite session cookie plus CSRF protection, built on the existing account system. Needs an additive backend change (cookie session endpoints); existing API token auth stays unchanged. Needs its own contract and security review before coding.
4. Look: close to the existing Piped interface, dark-first, plus a light theme. Quality-of-life polish: remember playback position and preferences (quality, volume, theme); keyboard shortcuts; persistent mini-player; feed options (hide watched, new-since-last-visit marker, group by channel); skeleton states and lazy thumbnails; good small-screen layout; SponsorBlock controls; readable comment threads.
5. Twitch readiness: live streams pinned at the top of the feed and channel pages, VODs ordered by post date. No special design, but use one source-agnostic item card with a kind (video, live, vod) so Twitch slots in later.

Sub-steps (one session each):
- 5a cookie-session backend: additive cookie-session endpoints (login/logout, current session) with CSRF protection, built on the existing account system; API token auth stays unchanged — only after its own contract and security review.
- 5b templating/layout skeleton + static assets embedded in the binary: layout shell (dark-first + light theme), htmx wiring, source-agnostic item card, page router, 404 page; Topcoat templating spike here, adopt only if clearly better.
- 5c browse/watch pages: home/trending, search results, channel pages, video page with player mount point and comments.
- 5d player island: small JS player (DASH, then SABR adapter, then HLS live) plus the persistent mini-player.
- 5e account/feed pages: login form, register/preferences, subscriptions with import/export UI over /x/import/subscriptions and /x/export/subscriptions, feed page.
- 5f polish: remember playback position and preferences (quality, volume, theme), keyboard shortcuts, feed options (hide watched, new-since-last-visit, group by channel), skeleton states and lazy thumbnails, good small-screen layout, SponsorBlock controls, readable comment threads.

5a (as built): additive `web_session.rs` module in the api crate, merged into the public router; the JSON API and token auth are unchanged. `POST /ui/login` (form-encoded username/password, same rate limits and key handling as /login via the shared perform_login) sets `rp_session` = 64-hex token as `HttpOnly; SameSite=Lax; Path=/ui; Max-Age=<session_ttl_secs>` (+ `Secure` only with X-Forwarded-Proto: https from a private/loopback peer) and 303-redirects to a sanitized next path (default /ui/); invalid credentials 303 to /ui/login?error=invalid; body > 4 KB 413. `POST /ui/logout` (form `csrf`) deletes only that session, idempotent 303 to /ui/login without a session, 403 on bad/missing CSRF. `GET /ui/session` returns `{"username","csrf"}` or 401 `{"error":"unauthorized","message":"Not signed in."}`. All three 404 "Accounts are not enabled on this instance." without a database. CSRF = hex(sha256("rustpiped-csrf-v1:" + token)), constant-time compare; every /ui POST needs an Origin (Referer fallback) whose scheme+host[:port] equals Host (X-Forwarded-Host only from a private peer), else 403 "Cross-site request rejected.". The cookie is hand-parsed (64 lowercase hex; duplicates or malformed values = signed out) and accepted only on /ui/* (tests prove /subscribed and /x/export/subscriptions stay 401 with a valid cookie). /ui responses get a /ui-only security-header layer (CSP, nosniff, DENY, same-origin, form-action). 13 ignored + 1 non-ignored route tests.

5b (as built): the `web` crate renders server-side with maud 0.27 (no axum feature; handlers return `Html(markup.into_string())`); owner decision after spike — Topcoat rejected (not mountable in axum, needs a runtime assets dir, pre-1.0), htmx arrives with 5c's pages. `layout(title, Option<&SessionView>, body)` emits the doctype via maud's `DOCTYPE` constant, `lang="en"`, viewport + color-scheme meta, the embedded stylesheet link, skip-to-content, a header/nav (Home; signed-in users get their name and a logout form with hidden csrf) and `<main id="content">`; no inline `<style>`, `<script>` or `on*` attributes. Routes (all behind 5a's security-header layer, which now inserts `no-store` only when no Cache-Control is present): `GET /ui/` — signed-in home (greeting + "Your feed will appear here." placeholder), signed-out 303 → /ui/login; `GET /ui/login` — form posting to /ui/login with a hidden `next` only when `sanitize_next` passes and differs from /ui/, an error line on `error=invalid` ("Wrong username or password."), signed-in 303 → /ui/; `GET /ui/static/app.css` — the embedded ~228-line dark-first stylesheet (light via prefers-color-scheme, responsive grid, focus outlines, reduced-motion), `public, max-age=31536000, immutable` only when `?v=` matches `css_hash` (first 16 hex of sha256 via `auth::hash_token`), else `no-cache`. Home and login without a database return the 404 "Accounts are not enabled on this instance."; static always works. `item_card(&CardItem)` renders the source-agnostic card: kind badge (live viewers / vod / duration), lazy thumbnail with fixed dimensions, title and channel links only through `safe_href` (accepts `/` or `https://` only; `//` protocol-relative is accepted as an edge and documented). Server: app.rs binds the ApiState to a variable and merges `web::router(state)` after the API router. 12 web unit tests + 5 non-ignored / 6 ignored route tests in server's web_pages_routes.rs.

5c-1 (as built): server-rendered search pages with htmx load-more. Vendored htmx 2.0.4 (`crates/web/assets/htmx.min.js`, unmodified; sha256 `e209dda5c8235479f3166defc7750e1dbcd5a5c1808b7792fc2e6733768fb447`; 0BSD; recorded in the HTMX.txt sidecar) served at `GET /ui/static/htmx.min.js` with the same `?v=` hash scheme as app.css (`htmx_hash`) and `Content-Type: text/javascript; charset=utf-8`. `GET /ui/search?q=&filter=<all|videos|channels|playlists>` (default `videos`, unknown filter falls back to `videos`, empty/whitespace `q` renders the layout page with a hint and no results; `q` truncated to 200 chars before extraction) reuses the public extractor trait `search`/`search_next` — no api-crate changes. Items map through the existing source-agnostic card: StreamItem → `/ui/watch?v=<id>` (the `v=` of the stream url), ChannelItem → `/ui/channel/<last /-segment>`, PlaylistItem → `/ui/playlist/<list=>`; unparseable links are dropped, `duration < 0` renders Live, `views < 0` hides the badge. Load-more: `GET /ui/search/more?q=&filter=&page=<token>` (opaque token percent-encoded) returns a layout-free `div.results` fragment with a "Load more" button carrying `hx-get`/`hx-target="this"`/`hx-swap="outerHTML"` pointing at the next token; the layout includes the htmx script once with `defer`. Errors: full-page extractor failure → 502 with a friendly page in the layout ("Search is temporarily unavailable"); fragment error → swappable `<div class="error">` with 200. URL safety: `url_encode` for q/token, `safe_href` rejects `//host`. 12 web unit tests (search, format, urlenc, card, layout, assets) + 9 route tests in server's web_search_routes.rs, all without a database.

5c-2 (as built): server-rendered channel page with htmx load-more uploads. Routes (axum 0.8 `{id}` capture syntax; `:id` panics) under the same 5a security-header layer: `GET /ui/channel/{id}` and `GET /ui/channel/{id}/more?page=<token>`, both validating the id with `valid_channel_id` (made `pub` in api's channel.rs, re-exported from lib.rs) — identical to the JSON route; invalid id → 400 friendly page, extractor `NotFound` → 404 friendly page, other `ExtractError` → 502 friendly page (no internals leaked); fragment errors → swappable `<div class="error">` with 200, and a fragment with a bad id or missing/empty `page` returns that error box. Page: banner + avatar through `safe_href`, name with verified mark, `format_count`-humanized subscriber count (shared with the card view counts), description escaped and truncated at 600 chars (`truncate_description`), uploads grid reusing the shared card, live streams (`duration < 0`) pinned first via `partition` with the rest in extractor order, and an empty `channel-actions` slot for a future subscribe button. Load-more: "Load more" button with `hx-get`/`hx-target="this"`/`hx-swap="outerHTML"` and the opaque token percent-encoded via `url_encode`. 6 web unit tests (channel_tests.rs) + 7 route tests in server's web_channel_routes.rs, all without a database; `cargo fmt --all` also re-wrapped one long line in card.rs.

5c-3 (as built): server-rendered video info page with htmx comments (player deferred to 5d). Three routes under the same 5a security-header layer: `GET /ui/watch?v=<id>` (full page), `GET /ui/watch/comments?v=<id>&page=<token>` ("Load more" fragment, self-replacing button) and `GET /ui/watch/replies?v=<id>&page=<token>` ("Show replies" fragment swapped into the parent comment's container with `hx-swap="innerHTML"`). The id validates through `VideoId::try_new` (11 chars `[A-Za-z0-9_-]`): missing/invalid → 400 friendly page ("Invalid video ID"), extractor `NotFound` → 404 ("Video not found"), any other `ExtractError` → 502 ("Video is temporarily unavailable"), all in the layout, no internals; a comments-fetch failure only swaps the comments section for a placeholder and the page stays 200. Full page (`watch_body` in `watch.rs`, no JS): an empty mount slot `div#player-slot.player-slot[data-video-id][data-poster]` (16:9, poster `<img>` while empty, filled by the 5d player island), `<h1>` + `<title>` = the escaped video title (fallback "Video"), uploader row (avatar through `safe_href`, name linking `/ui/channel/<last non-empty /-segment>` else plain span, verified ✔ mark, `format_count` subscriber count when > 0), stats row (`format_count` views/likes when ≥ 0, publish text, a LIVE badge with no duration when `livestream`), an empty `div.watch-actions` slot, the description (escaped, newlines preserved by CSS, never auto-linked, truncated at 1500 chars with a `<details>` "Show more" expand of the full text), chapters (one `<li>` per chapter, `format_duration` timestamp as seek link `/ui/watch?v=<id>&t=<seconds>`, chapter title), the first comments page and related videos as `stream_card`/`item_card` in the sidebar "Up next" section. Comment item (`comments.rs`): the author linked when the last segment of `commentor_url` is known, pinned 📌 / creator-heart ❤ / verified ✔ marks, publish text, the escaped text (newlines via CSS), `format_count` like count, reply count, and — only when `replies_page` exists — a "Show replies (N)" button (`hx-target="#replies-<comment_id>"`, the container every comment gets) loading the replies fragment; a disabled comments page renders "Comments are turned off." and an unavailable comments fetch "Comments are unavailable.", both inside the comments section so the page stays 200. Fragments have no layout: a bad id, an empty `page` token or any `comments_next` error renders 200 with the swappable `<div class="error">Comments are temporarily unavailable. Please try again in a minute.</div>`; tokens percent-encoded via `url_encode`, every URL through `safe_href`, no inline script or style. 11 web unit tests (watch_tests.rs) + 10 no-database route tests (server's web_watch_routes.rs, fake extractor); new modules `watch.rs`/`comments.rs` (+ `watch_tests.rs`) registered in lib.rs and the three routes in pages.rs, plus the watch CSS in app.css.

5c-4 (as built): server-rendered playlist page with htmx load-more. Two routes under the same 5a security-header layer: `GET /ui/playlist/{id}` (full page) and `GET /ui/playlist/{id}/more?page=<token>` (layout-free fragment), both reusing the public extractor core `playlist`/`playlist_next` — no api-crate changes. ID validation is a web-local `valid_playlist_id` (2 to 64 chars, `[A-Za-z0-9_-]`): as built it is stricter than the JSON route, which only rejects empty IDs (and axum 0.8 does not route an empty trailing segment, so `/ui/playlist/` falls through to 404 anyway); invalid → 400 friendly page ("Invalid playlist ID"), extractor `NotFound` → 404 ("Playlist not found"), any other `ExtractError` → 502 ("Playlist is temporarily unavailable"), all in the layout without internals; fragment errors (bad id, empty `page`, or any extractor failure) → swappable `<div class="error">` with 200. Page: header — thumbnail via `safe_href` only, `<h1>` + `<title>` = the escaped playlist name (fallback the id), the uploader linking `/ui/channel/<last non-empty /-segment>` (plain span otherwise), the `format_count` video count when > 0, the description escaped and truncated at 600 chars (reusing `channel::truncate_description`), and the empty `playlist-actions` slot for the future bookmark/positions toggle; items are the shared `stream_card`/`item_card` with the watch URL overridden to `/ui/watch?v=<encoded video id>&list=<encoded playlist id>` (`v=` percent-decoded from the stream url), stream items only, extractor order preserved (no live pinning — playlist order matters); "Load more" button with the same htmx attributes as the other pages and the opaque token percent-encoded via `url_encode`. 6 web unit tests (playlist_tests.rs) + 8 route tests in server's web_playlist_routes.rs (fake extractor double like web_channel_routes), all without a database.

5d-1 (as built): player island v1 — a hand-written, dependency-free `player.js` (ES2017 IIFE, `"use strict"`, DOM APIs only: no innerHTML/outerHTML/insertAdjacentHTML/document.write/eval; every URL set via `setAttribute` only after a same-origin/`https:` check) fills `#player-slot` on the watch page with a native `<video>` playing the best MUXED progressive stream from `GET /streams/<id>` (fetched with `credentials: "same-origin"`). Selection: `videoStreams` with `videoOnly === false` and a url starting `/` or `https://`, `video/mp4` preferred, then highest height; default quality = highest ≤ 720p else the highest. No muxed stream (Ios client / live) → poster kept and the message "This video needs the HD/live player (coming soon).", no `<video>` created. Quality `<select>` (only when > 1 quality) preserves time + play state on switch; subtitles are `<track kind="subtitles">` (cap 20, off by default); resume position in localStorage `rp:pos:<id>` (written ≤ every 5 s while playing + on pause/pagehide; removed within 10 s of the end or on `ended`; start at `data-start`, else a saved position > 5 s; every storage access in try/catch); prefs in `rp:prefs` `{volume 0..1, muted, rate 0.25..3}` persisted on volumechange/ratechange; keyboard shortcuts (ignored inside input/textarea/select/contenteditable and with ctrl/alt/meta held): space/k play-pause, j/l −10/+10 s, arrows ±5 s, m mute, f fullscreen, </> rate ±0.25, 0-9 jump to 0-90%; `preventDefault` only on handled keys; error UI "Could not load the video." + a Retry button that re-runs init (plus max 3 auto retries with backoff) — the IIFE never throws. Asset contract exactly like htmx: `include_str!`, `GET /ui/static/player.js`, `?v=` = first 16 hex of sha256 (`player_hash()` via `auth::hash_token`) → `public, max-age=31536000, immutable` when the hash matches else `no-cache`, `Content-Type: text/javascript; charset=utf-8`. Only the watch page loads it: `<script src="/ui/static/player.js?v=<hash>" defer>` as the first child of `watch-grid` in `watch_body` (not in the layout); the slot keeps its data attrs and gains `data-start` when `t` is a non-negative integer ≤ 86400 (else omitted); no inline script or style. Player styles appended to app.css (`.player-shell`, `.player-quality`, `.player-message`, `.player-retry`). Tests: 3 asset unit + 3 watch unit (incl. script tag with hash + `data-start` clamp) + 7 no-database route tests in server's web_player_routes.rs (content-type + immutable/no-cache, watch-only loading, security headers, CSP unchanged without `blob:`). Scout for 5d-2: hls.js for live/adaptive needs a CSP edit (`media-src 'self' blob: https:`, `worker-src 'self' blob:`); the mini-player needs htmx `hx-boost` + `hx-preserve` so the island survives page swaps. Manual testing note: playback itself was NOT verified in a real browser (none available) — covered by `node --check` syntax validation, unit tests on the served asset, and route tests on the delivered bytes; watch for native-mp4 quirks (seek, quality switch) in a browser before 5d-2.

5d-2a (as built): server-generated DASH manifest `GET /x/dash/{videoId}.mpd`. Route `/x/dash/{video_id}` (axum 0.8 rejects a literal suffix after a path parameter, so the handler strips the mandatory `.mpd` suffix — missing suffix is 400), then the same `VideoId::try_new` validation (400), the same extractor call as `/streams` and the same `ApiError` style; 200 `application/dash+xml` + `Cache-Control: no-store` (the cache_control middleware skips /x paths); live video or no usable adaptive stream → 404 "No DASH streams for this video". The MPD is static on-demand with one Period; AdaptationSets are keyed by (MIME type, codec family) with `contentType` video/audio; itags are deduped within a set; each Representation has `codecs`, `bandwidth` and, when known, video width/height/frameRate; audio sets get `AudioChannelConfiguration value="2"` and `lang` only when a locale is known; every URL is rewritten through `proxy_streams` before the build and skipped unless it starts with `/` or http(s):// (defense-in-depth against javascript:/data:); muxed (videoOnly) entries and streams without URL or byte ranges are skipped; Representations are sorted by ascending bandwidth. `xml_escape` handles `& < > " '` (unit-tested). 9 api unit tests (dash_manifest_tests.rs, roxmltree 0.20 dev-dep, `has_tag_name` lookups) + 7 no-net server route tests (dash_routes.rs, DashTestExtractor fake double like web_watch_routes; Throttled → 503) + 1 ignored live test.
- 5d-2a-fix: review fixes — every AdaptationSet carries `mimeType` = the stream MIME without parameters and sets are keyed by (base MIME, codec family) with only video/mp4, video/webm, audio/mp4, audio/webm accepted (others skipped); Representation children follow the MPD schema order AudioChannelConfiguration → BaseURL → SegmentBase; stream URLs are accepted only as relative `/proxy/` paths or absolute URLs under the configured public proxy base (`build_mpd` now takes the proxy base, so the manifest can never point a browser at an upstream host). 5 new api unit tests + 1 route test `dash_manifest_urls_never_point_upstream`.

5d-2b (as built): Shaka Player 5.3.4 for HD (DASH) and live (HLS) playback on the watch page. Vendoring: `crates/web/assets/shaka-player.compiled.js` (889351 bytes), sha256 `76e6481647db316c197e13bdd7e344f16dd568871e07b46c8f5f4346c582758c`, Apache-2.0 (`SHAKA-LICENSE.txt`), facts recorded in the `SHAKA.txt` sidecar (name + version + sha256 + licence). Assets: `SHAKA` const, `shaka_hash()` (same first-16-hex-of-sha256 scheme) and `GET /ui/static/shaka.js` with the same content-type / immutable-when-hash-matches / no-cache headers as the other assets. CSP: the one-line change `media-src 'self' blob: https:` (Shaka's MSE pipeline feeds the video element via `blob:` MediaSource objects); no `worker-src` was added because the compiled build spawns no workers. Watch page: the shaka script tag is rendered before player.js (both `defer`, so `window.shaka` is set first). player.js: on init, `shakaReady()` = `window.shaka.Player` present + `polyfill.installAll()` once (module flag) + `isBrowserSupported() === true` (missing function → native path); VOD loads `GET /x/dash/<id>.mpd` at the saved resume position, live loads `payload.hls` at 0 after a `safeHlsUrl` check (relative `/` but not `//`, or `https://` under the page origin); one-attempt semantics — a `shakaTried` module flag is set when the attempt starts so the native Retry button never re-attempts Shaka; any error (promise rejection or the player's `error` event) calls the idempotent `fail()` that destroys the player, resolves false, and the slot is cleared and the unchanged native muxed path (`pickMuxed`/`buildPlayer`) runs; every Shaka API call is guarded by a `typeof === "function"` check with the native path as fallback. `makeVideo()` was factored out of `buildPlayer` (same attributes incl. poster) and shared with the Shaka shell. Adaptive picker: "Auto" + the distinct variant heights descending from `getVariantTracks()`; a concrete pick does `configure({abr:{enabled:false}})` + `selectVariantTrack(track, true)`, "Auto" does `configure({abr:{enabled:true}})`; it reuses the existing `.player-quality` class and is attached to the media shell. Subtitles: `addTextTrackAsync(url, code, "subtitles", mime)` per safe entry, mime default `text/vtt`, capped at MAX_TRACKS (20), rejections ignored. `web_player_routes.rs` `send()` body limit raised 64 KB → 1 MB (the asset is ~870 KB). Tests: 3 asset unit tests (hash stable + 16 hex; sidecar + licence exist and name the version, sha256 and Apache; no `eval(`/`new Function` in the vendored file), 1 watch unit test (shaka tag before player tag), route tests: the CSP test renamed `csp_header_unchanged_and_blocks_blob` → `csp_allows_blob_media_only` (asserts `media-src 'self' blob: https:` and that `blob:` appears exactly once), plus `shaka_js_served_with_content_type_and_immutable_cache_when_hash_matches`, `search_page_does_not_load_shaka`, `channel_page_does_not_load_shaka`, `watch_page_csp_has_blob_media_src`; the shared CSP const updated in the 6 server test files. Manual testing note: playback itself was NOT verified in a real browser (none available) — HD VOD playback, quality switching, live HLS and the fallback are manual-only; `node --check` passes, a one-shot scan of the vendored bundle found 6 of 9 API names (addTextTrackAsync, attach, configure, destroy, getVariantTracks, load — selectVariantTrack, isBrowserSupported, installAll not found as literals), and every call is typeof-guarded with the native path as fallback, so a missing name degrades to the native player rather than crashing.

5d-4 (as built): SponsorBlock segments + skip controls + chapters in the player. player.js had grown past the ~900-line limit (1121 lines), so the whole SponsorBlock + chapters section moved to a new asset `crates/web/assets/player-sb.js`: its own IIFE (`"use strict"`, DOM APIs only, no innerHTML/outerHTML/insertAdjacentHTML/document.write/eval, never throws), served with exactly the same asset contract as player.js — `PLAYER_SB` const, `player_sb_hash()` (first 16 hex of sha256), `GET /ui/static/player-sb.js`, immutable when the `?v=` hash matches else no-cache, `text/javascript; charset=utf-8` — and loaded on the watch page only, `defer`, after the player.js tag. Event contract: player.js keeps building only the `<video>` + controls and, once the video is in the slot, sets `slot.rpReady = detail` and dispatches ONE `rp:player-ready` CustomEvent (detail `{video, payload, id}`) per built player — both the native and the Shaka path, skipped when no stream could be built; `buildPlayer` now returns false in that case. player-sb.js listens on `#player-slot` and also checks `slot.rpReady` when it loaded after the event. Features: `div.player-segbar` (aria-hidden) under the video with clickable `div.seg.seg-<category>` pieces + `span.chap` chapter ticks, rebuilt on `durationchange`; the 8 known categories (sponsor, selfpromo, interaction, intro, outro, preview, music_offtopic, filler), each mode auto/manual/off; only `actionType === "skip"` segments apply; auto skips once per page load with a "Skipped <category>" toast + Undo; manual shows a "Skip <category>" button while inside; segments fetched from `/sponsors/{id}?category=<url-encoded JSON array of enabled categories>`, failure or non-200 silent, no fetch when every category is off. Settings: `<details class="player-settings">` with one `<select>` per category; prefs in localStorage `rp:sb` JSON, validated, every access in try/catch, works without storage; a refetch happens only on off→on changes. Server-rendered `a.chapter-time` links are enhanced when a player is present (preventDefault + seek + `history.replaceState`) and stay plain links otherwise; a `data-rp-bound` attribute guards against double binding. The segbar colours, ticks, toast and settings styles are the uncommitted CSS block in app.css. Tests: 4 asset tests (16-hex stable hash, no dynamic HTML/eval, strict + IIFE, known-categories-only check) + 3 route tests (served with content type + immutable cache when hash matches, watch page loads player-sb after player, search page does not load player-sb).

5d-5a (as built): htmx boosted navigation + on-demand player loader — the mini-player foundation, visible behaviour unchanged (the loader replays the old deferred ordering shaka → player → player-sb). `crates/web/assets/ui.js`: plain ES2017 single IIFE, `"use strict"`, DOM APIs only, no innerHTML/outerHTML/insertAdjacentHTML/document.write/eval/new Function, never throws; served with exactly the same asset contract as player.js — `UI` const, `ui_hash()` (first 16 hex of sha256), `GET /ui/static/ui.js`, immutable when the `?v=` hash matches else no-cache, `text/javascript; charset=utf-8` — and loaded `defer` in the layout head on EVERY /ui page, after the htmx tag (htmx stays the first `<script>`). Navigation: the layout body carries `hx-boost="true"`; the login form (pages.rs) and the logout form (layout.rs) carry `hx-boost="false"` so auth changes stay full page navigations. Watch page: no direct player script tags anymore; `#player-slot` carries `data-shaka-src` / `data-player-src` / `data-player-sb-src` (hashed URLs, both the start/None variants). ui.js `boot()` runs on DOMContentLoaded (or immediately if already loaded) and on `htmx:afterSettle` (one listener bound once); it reads `#player-slot`, skips when `dataset.rpInit === "1"`, validates each URL (starts `/ui/static/`, no `//` after the first char) and appends the scripts in order via `createElement("script")` with `s.async = false` into `document.head`, each at most once per page lifetime (a Set plus a pending Promise), then `window.rpPlayer.init(slot)`; `htmx:beforeSwap` calls `window.rpPlayer.teardown` when present. player.js: no auto-init anymore; public `window.rpPlayer = {init(slot), teardown()}`; `init` validates the slot's `data-video-id` against `VIDEO_ID`, sets `dataset.rpInit="1"` first, rebinds the module state (slot/videoId/poster/startAttribute/positionKey, `shakaTried=false`, `autoRetries=0`, `lastSavedAt=-Infinity`) and starts playback (the internal `init` is now `startPlayback`); `teardown` pauses the video, destroys the Shaka player (rejections ignored) and clears all current-player state; the keyboard/pagehide listeners are registered once at load and act on the current player (no-op when none). player-sb.js: its document-level `rp:player-ready` listener is registered once and reacts to every new slot (`event.target` must be `#player-slot`); `announceReady`'s CustomEvent now carries `bubbles: true` so it reaches the document. Tests: 3 asset unit tests (16-hex stable hash, no dynamic HTML/eval, strict + IIFE), 2 layout unit tests (ui.js tag with hash after htmx + `body hx-boost="true"`; the logout form's `hx-boost="false"`), watch unit tests changed to the data-*-src attributes + no direct player script tags; route tests: `watch_page_exposes_player_script_url` / `watch_page_exposes_player_sb_script_url` (data attributes with hashes, no ordering), every search/channel "does not load" test additionally asserts no data-*-src attributes (shared `assert_no_player_src_attributes`), `ui_js_served_with_content_type_and_immutable_cache_when_hash_matches` + `ui_js_no_cache_without_matching_hash`; web_pages_routes: the login form's `hx-boost="false"` plus the ui.js tag and body `hx-boost` asserted on the home/login/search pages (the layout test covers every /ui page including channel and playlist; the watch page is covered by the web_player_routes and layout tests).

5d-5b (as built): persistent mini-player across boosted navigation. Layout: `layout()` renders `div id="mini-player" class="mini-player" hx-preserve="true" hidden` as the last direct child of `body`, after `main`, so hx-boost swaps keep it on every /ui page (the login page renders through `layout()` too). player.js: new state `title` (from the /streams payload title, falling back to the video id, set in `startPlayback`) and `mini` flag; `toMini(miniEl)` (sync) moves the shell (the container holding the `<video>`) into `#mini-player`, builds a `.mini-bar` (title from the payload, Expand link `/ui/watch?v=<id>&t=<floor(currentTime)>` with the id and integer only, Close button), unhides the container, and marks the state; `fromMini(slot)` moves the shell back into the slot; `clearMini(miniEl)` is shared by both and empties + hides the container; `teardown` additionally clears the mini state and title. `window.rpPlayer` gains `toMini, fromMini, currentVideo(), videoId()`. ui.js: `htmx:beforeSwap` handler — when the current video has `currentTime > 0`, is not `ended`, and the navigation is not to the same video's watch page (path parsed from `event.detail.requestConfig.path`, `/ui/watch` + `v=<id>`), it calls `toMini` on the preserved `#mini-player` (missing → teardown); otherwise teardown as before. `boot()` afterSettle: when the new `#player-slot` carries the same `data-video-id`, `fromMini(slot)` (the player is untouched); a different id tears down (clearing the mini) and runs the normal init chain. Keyboard shortcuts and SponsorBlock keep working in the mini (they act on the current player); toasts follow the shell (player-sb.js appends the toast to the shell instead of the slot); segbar and settings are hidden in the mini via `.mini-player .player-segbar, .mini-player .player-settings { display: none }`. CSS: `.mini-player` fixed bottom-right, 320px wide (max 45vw), shell switched from `position:absolute; inset:0` to `position:relative; aspect-ratio: 16/9` with explicit video sizing (the `.player-slot video` rules no longer match inside the mini); `.mini-bar` with ellipsized title and accent Expand/Close buttons; `[hidden] { display: none }`; uses the existing `--bg-raised --bg-hover --text --accent --accent-text --radius` vars. Tests: layout unit `layout_renders_hidden_preserved_mini_player`; asset unit `player_asset_exposes_to_mini_and_from_mini` + `ui_asset_moves_to_mini_on_before_swap`; web_pages_routes (ignored, DB) `every_ui_page_has_mini_player_container` on home, login, search, channel, playlist, watch — the login check runs signed out because signed-in users are redirected home. Note: player.js is now 944 lines, above the ~900 soft limit; split the mini-player code into its own asset in a later cleanup. Manual browser testing only (no browser available): playback itself unverified; `node --check` passes for all three assets.

5e-1 (as built): server-rendered subscription feed page `GET /ui/feed` (+ `GET /ui/feed/more?offset=N` fragment) in the web crate (feed.rs), logged-in only, reusing the JSON `/feed` core — api's `subscription_ids` + `authenticated_feed_items` made `pub` and re-exported from the api lib (JSON behaviour unchanged). No database: `WebSessionRejection::NotEnabled` → 404 `{"error":"notEnabled","message":"Accounts are not enabled on this instance."}`; not signed in / invalid / expired session → 303 `/ui/login?next=/ui/feed`; fragment without a session → 200 login fragment; fragment db/subscription errors → 200 `<div class="error">`. Ordering: pure `order_feed` — live (`duration < 0`) first in core order, the rest newest-first with unknown dates last and stable. Flat view: the shared cards, PAGE_SIZE 60, "Load more" `hx-get`/`hx-target="this"`/`hx-swap="outerHTML"` at offset+60; offset integer-only clamped 0..=10000. Grouped view `?group=channel`: first 300 items (GROUPED_LIMIT), `group_by_channel` (channel id from the last `/channel/<id>` segment of the uploader url), `h2.feed-group` headings linking `/ui/channel/<id>` through `safe_href`, groups by newest item, live first inside a group, no load-more; a "Newest first" / "Group by channel" toggle pair (`.active`). Empty feed: "You are not subscribed to any channel yet." + link to `/ui/search`. Layout nav: "Feed" link only with a session. CSS: `.feed-toggle` pills, `.feed-group` heading, `.feed-empty`. 6 unit tests (feed_tests.rs, fixed names) + `layout_shows_feed_link_only_with_session`; 7 route tests in web_feed_routes.rs — 2 non-ignored (no-db 404 JSON, security headers) + 5 `#[ignore = "requires test database"]` (login redirect, login fragment, logged-in render, group headings, offset clamp).

5e-2 (as built): subscriptions page + subscribe/unsubscribe buttons. New web module `subscriptions.rs`: `GET /ui/subscriptions` is logged-in only — reuses the JSON core `db.session_user` + `list_user_subscriptions`; the page is `h1` "Subscriptions (N)" + `ul.sub-list` of `li.sub-row` per channel (name link `a.sub-name` → `/ui/channel/<id>`, plus `form.sub-unsub` POSTing to `/ui/unsubscribe` with hidden channel_id/csrf/next=/ui/subscriptions and `hx-boost="false"`); the empty state is "You are not subscribed to any channel yet." + a link to `/ui/search`. `POST /ui/subscribe` / `POST /ui/unsubscribe` share one `mutate` form post (fields via `parse_form`, now re-exported from the api lib) with the same checks in the same order as the logout form: no database → 404 NOT_ENABLED (HTML); body > 4 KB → 413 TOO_LARGE; Origin/Referer must match Host → 403 CROSS_SITE; no session → 303 `/ui/login?next=<sanitized>`; missing or mismatched CSRF → 403 INVALID_CSRF (constant-time compare); missing or invalid channel id → 400 INVALID_REQUEST; then the JSON core `subscribe_user` (idempotent) / `unsubscribe_user`; success → 303 to the sanitized `next` (default /ui/). Channel page: `channel_header`/`channel_body` gained an `actions: &Markup` param; `channel_page` computes it — no database or no session → a login link `/ui/login?next=/ui/channel/<id>`; with a session → the subscribe or unsubscribe form `channel-sub` (next = the channel page), empty on `session_user`/`is_subscribed` failure. Layout nav: "Subscriptions" link only with a session. axum 0.8 has no `response::text`, so a local `text(status, &'static str)` helper. CSS: `.sub-empty`/`.sub-list`/`.sub-row`/`.sub-name`/`.sub-unsub`/`.channel-sub`. 7 unit tests (subscriptions_tests.rs) + 11 route tests (web_subscriptions_routes.rs, stub channel extractor): 4 non-ignored (no-db page 404 HTML NOT_ENABLED, no-db subscribe 404, empty channel actions without db, security headers) + 7 ignored (wrong and missing CSRF 403, foreign origin 403, no session → login with next, invalid channel id 400, subscribe → unsubscribe round trip on the page, next sanitized — https:// and non-/ui paths both land on /ui/, page lists channels from JSON subscribes).

5e-3 (as built): subscriptions import/export UI. New web module `subscriptions_io.rs`: the page handler now renders `subscriptions_page_body(rows, csrf, imported)` = optional "Imported N channels." notice (`?imported=<N>` query, valid u32 only; N = rows the import inserted, per `db.import_subscriptions` "number of rows inserted") + the 5e-2 body + an Export section with four download links (`/ui/subscriptions/export?format=piped|newpipe|freetube|takeout`) + an Import `form.sub-import-form` (multipart/form-data, `enctype`, hidden csrf, file input with accept list, `hx-boost="false"`). `GET /ui/subscriptions/export?format=<f>`: no session → 303 `/ui/login?next=/ui/subscriptions`; no db → 404 NOT_ENABLED; rows from `db.list_subscriptions` with the same name-falls-back-to-channel-id mapping as /x; content type/filename/body come from the new api `pub fn export_parts(&[ExportChannel], &str) -> Option<(String,String,String)>` (crates/api/src/subscriptions_io.rs, re-exported from the api lib) holding the /x CT/filename/body table — the /x handler now calls it after its early 400 guard, so /x stays byte-identical; unknown format → 400 "Unknown export format."; response `Content-Disposition: attachment; filename="..."` + the /ui security-header layer (no-store). `POST /ui/subscriptions/import` (multipart; csrf field + file field): route-layer `DefaultBodyLimit::max(MAX_IMPORT_BYTES + 16 KiB)` (axum's default 2 MB would reject /x-legal bodies; the parser limit `sub_formats::MAX_IMPORT_BYTES` = 2,000,000 is the same limit /x enforces); handler check order: no db → 404 NOT_ENABLED → Origin/Referer → 403 CROSS_SITE → no session → 303 login → missing csrf/file → 400 → constant-time CSRF → 403 INVALID_CSRF → file > MAX_IMPORT_BYTES → 413 TOO_LARGE → `sub_formats::parse_subscription_import` → 400 UNRECOGNIZED (TooLarge variant → 413; no stack, no upload echo) → idempotent `db.import_subscriptions(replace=false)` → 303 `/ui/subscriptions?imported=<N>`. web Cargo.toml adds the axum `multipart` feature (multer 3.1.0); `text` helper in subscriptions.rs made `pub(crate)`. 5e-2 nit fixed: the mutate doc's `next` fallback says `(or /ui/)` (code unchanged). CSS: `.sub-notice`, `.sub-export`, `.sub-import`, `.sub-export-links`, `.sub-import-form`. 4 fixed-name unit tests (subscriptions_tests.rs: export links for the four formats, import form has csrf + multipart, imported notice renders, bad imported param ignored) + 11 route tests in web_subscriptions_io_routes.rs (hand-built multipart bodies, fixed boundary `piped-test-boundary`, no new dev-deps): 4 non-ignored (import_without_database_is_404, export_without_database_is_404, export_unknown_format_is_400_or_404_without_db — asserts the no-db 404 fires first, subscriptions_io_pages_carry_security_headers) + 7 `#[ignore = "requires test database"]` (export_requires_session_redirects, export_piped_matches_x_route_body, import_requires_csrf_403, import_rejects_foreign_origin_403, import_invalid_file_is_400, import_piped_then_export_round_trip, import_too_large_is_413 — 2,050,000-byte file, over MAX_IMPORT_BYTES, under the route limit).

5f-1 (as built): mini-player logic split out of player.js into a new island asset `crates/web/assets/player-mini.js`, in the player-sb.js convention — own IIFE (`"use strict"`, DOM APIs only, no innerHTML/outerHTML/insertAdjacentHTML/document.write/eval/new Function, no globals leaked) — with the same delivery contract as the other assets: `PLAYER_MINI` const, `player_mini_hash()` (first 16 hex of sha256), `GET /ui/static/player-mini.js` (same content type, immutable when the `?v=` hash matches else no-cache), route in pages.rs between player.js and player-sb.js, re-exported from the web lib; ui.js loader reads the new `data-player-mini-src` on `#player-slot` (both HTML branches) and appends it after `data-player-src` in the shaka → player → player-sb → player-mini chain. The moved block is byte-identical (sed line-range cut, diff-verified against the pre-move committed blob). The island keeps its own state (`video`, `videoId`, `title`, `slot`, `mini`) synced from the existing `rp:player-ready` event (detail `{video, payload, id}`; title = payload title when a non-empty string, else the video id) and holds a local `teardown()` wrapper delegating to `window.rpPlayer.teardown()` (no recursion: the clear hook does not call teardown). Exports: `window.rpMiniPlayer = { clear }` where `clear` is the original teardown mini block (clearMini on `#mini-player` + `mini = false`), called from player.js `teardown` as `if (window.rpMiniPlayer) { window.rpMiniPlayer.clear(); }`; `toMini`/`fromMini` registered on `window.rpPlayer` (guarded; the load chain loads player before player-mini, so the guard always passes in practice). player.js: `mini`/`title` state and the mini block deleted (944 → 845 lines, still over the ~300 limit — the rest of the split stays in the backlog), `window.rpPlayer` keeps `init, teardown, currentVideo, videoId`; player.js throws no JS error when player-mini.js is absent (all hooks guarded). No viewer behaviour change. Tests: renamed `player_asset_exposes_to_mini_and_from_mini` → `player_asset_exposes_current_video_and_id` (keeps the currentVideo/videoId asserts on PLAYER) + new `player_mini_asset_exposes_to_mini_and_from_mini` (registration lines + `window.rpMiniPlayer` on PLAYER_MINI); new player-mini triple in assets_tests.rs (stable 16-hex hash, no dynamic HTML/eval, strict IIFE); watch_tests.rs: `data-player-mini-src` assert in the hash test + `"player-mini.js"` in the no-direct-script list; web_player_routes.rs: new `player_mini_js_served_with_content_type_and_immutable_cache_when_hash_matches` + `watch_page_exposes_player_mini_script_url`, `"data-player-mini-src"` in `assert_no_player_src_attributes`.

5f-2 (as built): the no-database 404 is unified on /ui. Shared helper in the web crate's pages.rs: `pub const NOT_ENABLED` ("Accounts are not enabled on this instance.") + `pub fn not_enabled_page()` — a 404 `text/html` response rendering the layout shell (anonymous, `None` session) with `h1 "Subscriptions"` + `p NOT_ENABLED`, exactly the markup the subscriptions no-database 404 already served. Every /ui no-database path now returns it: `GET /ui/` (home), `GET /ui/login`, `GET /ui/feed`, `GET /ui/feed/more`, `GET /ui/subscriptions`, `POST /ui/subscribe`, `POST /ui/unsubscribe`, `GET /ui/subscriptions/export`, `POST /ui/subscriptions/import` — the old per-handler JSON responses (`WebSessionRejection::NotEnabled.into_response()` and `ApiError::not_found(NOT_ENABLED).user_facing()`) and the unreachable no-database branches after a valid session (a valid session implies a database) are replaced with the helper; the local NOT_ENABLED consts in subscriptions.rs / subscriptions_io.rs are removed (ApiError imports stay, still used for 400/503 responses). /ui/subscriptions output is byte-identical; home/login and the four POST/fragment routes change body content-type from JSON (or, for /ui/feed/more, a 200 login fragment) to `text/html; charset=utf-8` with the same 404 status; security headers come from the router layer unchanged. The api-crate session routes (POST /ui/login, POST /ui/logout, GET /ui/session) are untouched (still JSON 404 without a db). Tests: `feed_without_database_is_404` renamed to `ui_feed_without_database_is_html_404` (web_feed_routes.rs; JSON field asserts → content-type + NOT_ENABLED marker asserts, 404 kept) + new `ui_feed_more_without_database_is_html_404`; `ui_home_without_database_returns_accounts_disabled_404` converted the same way (same name); new `ui_no_database_pages_share_one_body` (web_pages_routes.rs) — the 8 routes home, login, feed, feed/more, subscriptions, subscriptions/export?format=piped, subscribe, unsubscribe all 404 with one identical body and content type. The no-database tests in web_subscriptions_routes.rs / web_subscriptions_io_routes.rs only assert the NOT_ENABLED marker and pass unchanged.
5f-3 (as built): opt-in feed filters on /ui/feed, both default OFF — `?hide_watched=1` drops uploads whose video id (parsed from the item url `/watch?v=<id>` via VideoId) is in the user's youtube watch_history (unresolvable ids are kept) and `?since=last` keeps only uploads strictly newer than the last visit (equal = not new; unknown upload time -1 is dropped); a plain `?since=<digits>` accepts 0..=u32::MAX and ignores anything else (no error). Pages with no filter params are byte-identical: the header keeps the old toggle-pair markup and the filter toolbar renders only when a filter is active (plain links, no JS). db: migration 20261110000004_last_feed_seen.sql adds `users.last_feed_seen_at timestamptz`; new db fns `watched_video_ids` (history.rs, service 'youtube') and `feed_seen_at` / `touch_feed_seen` (users.rs), wrapped by api/src/web_feed.rs and re-exported from the api lib. web: new feed_filter.rs module — `FeedFilters { hide_watched, since: Option<i64> }`, SinceRequest, and the pure fns (hide_watched_requested, since_requested, parse_since, item_video_id, hide_watched, since_newer, apply_filters, feed_query/feed_url/feed_url_last_visit, load_more, filter_toolbar, feed_header, format_utc_minutes via civil-from-days, no time dep); filtering is applied before ordering and offset slicing, load-more re-sends the filters (since resolved to unix seconds), and an empty filtered result shows "Nothing to show with these filters." with a clear link. Last-visit definition: a plain /ui/feed page 1 with no since param and a valid session touches last_feed_seen_at after the data is ready; /ui/feed/more and any since= request never touch. Touch failure is ignored silently (page still served; the codebase has no logging crate and none was added). web-only users have no server-side watch history until 5f-4 (web player writes watch history). Tests: feed_filter_tests.rs pure fns (param parsing, video-id resolution, both filters, query/url building, toolbar + load-more hrefs, format_utc_minutes) and 6 ignored route tests in web_feed_routes.rs.
5f-4 (as built): web player writes watch history. New `POST /ui/history` (form-urlencoded: video_id, position, optional duration, csrf, optional title ≤200 chars) → always 204 when valid, never a redirect. Check order: db present (shared 5f-2 no-db 404) → body ≤4 KiB (413 TOO_LARGE) → Origin/Referer same-host (403 "Cross-site request rejected.") → session cookie (401 empty body, no redirect) → csrf constant-time vs session token (403 "Invalid CSRF token.") → VideoId::try_new (400 "Invalid request sent.") → clamp (position ≥0, ≤ duration if present, else ≤86400 s — never an error) → users.history_enabled false → 204 writing nothing → same db.record_watch core as `POST /x/history` (service None → 'youtube', session metadata None×3). Core wrapper api/src/web_history.rs `record_web_watch(db, user, video_id, position, duration, title) -> Result<bool, ApiError>` (Ok(false) when disabled, no write). Watch page: `#player-slot` gets `data-history-csrf` (the session's verify_csrf token) + `data-history-url="/ui/history"` + `data-player-history-src` ONLY when a session exists AND a db is present; logged-out pages expose neither attribute (asserted). New asset player-history.js (strict IIFE, node --check clean): when both attrs present — same-origin form fetch every 30 s while playing, on `pause` and `ended`, and on `pagehide` via navigator.sendBeacon; never sends position 0 (skips until playback moves); all errors swallowed silently; localStorage resume untouched; hooks `rp:player-ready` like player-mini. Loaded via ui.js urls array. 5f-3 fix: `should_touch_feed_seen(filters) = filters.since.is_none()` — a plain /ui/feed page-1 visit touches last_feed_seen whenever `since` is ABSENT, even with hide_watched=1 (pure fn + 2 unit tests; the since=last visit itself never touches, so it stays a pure read). Routes: pages.rs adds `/ui/history` + `/ui/static/player-history.js` (same immutable `?v=` cache as other assets). Tests: web_history_routes.rs — non-ignored `history_without_database_is_404`, `history_post_security_headers`; ignored (db) `history_post_requires_session_401` (empty body, no Location), `history_post_requires_csrf_403`, `history_post_rejects_foreign_origin_403`, `history_post_invalid_video_id_400` (csrf parsed from the logged-in watch page's data-history-csrf), `history_post_writes_row_and_hide_watched_uses_it` (row stored with title; hide_watched=1 feed drops the watched upload, unfiltered feed keeps it), `history_post_respects_history_enabled_false` (204, no row), `history_post_clamps_position` (999999/duration 600 → 600), `feed_hide_watched_visit_still_touches_timestamp`, `watch_page_exposes_history_attrs_only_when_logged_in`; assets_tests.rs: player_history hash/no-eval/strict-IIFE. Security rationale: the token is the same one `verify_csrf` checks, so the form-POST CSRF story is unchanged; the route never redirects (a 302 would leak the token-bearing form to another host's navigation) and 401/403 bodies are fixed strings with no user input.
5h-1 (as built): per-playlist "Don't remember playback positions" toggle in the web UI, reusing the existing Phase-4 playlist_prefs storage (no schema change). web: new playlist_prefs.rs — GET /ui/playlist/{id} adds form.playlist-prefs under the header when a valid session + db exist (checkbox reflects the stored opt-out; hidden remember=1 + checkbox value=0 + hidden next=/ui/playlist/{id}; parse_form last-wins ⇒ checked→remember=0, unchecked→remember=1) + POST /ui/playlist/{id}/prefs with the mutate-style check order: db (shared 5f-2 no-db 404) → body ≤4 KiB (413 TOO_LARGE) → Origin/Referer same-host (403 CROSS_SITE) → session (NotEnabled 404 / login redirect with sanitized next) → csrf constant-time (403 INVALID_CSRF) → valid_playlist_id (400) → remember exactly 0/1 (400) → set → 303 to sanitized next (default /ui/playlist/{id}). api wrapper web_playlist_prefs.rs: playlist_remember (default true when None) + set_playlist_remember, both map_err → ApiError::unavailable.user_facing. playlist.rs: item links keep the pre-existing &list=<percent-encoded id> behaviour unchanged (contract item 4 was already satisfied by existing code; the valid_playlist_id gate applies only on the read side in GET /ui/watch, where an invalid list is ignored); playlist_body takes a 5th prefs: Option<Markup> arg. watch.rs: reads the list query param; when session valid + db + valid list + session_user + remember=false the player slot gets data-no-history="1" and no data-history-csrf/data-history-url (no_history in both maud arms). JS: player.js (position restore) and player-history.js (30 s/pause/ended/pagehide beacon) skip entirely when the slot has data-no-history. Tests: web_playlist_prefs_routes.rs — non-ignored playlist_prefs_post_without_database_is_404, playlist_page_without_session_has_no_prefs_form, playlist_item_links_carry_list_param, watch_page_ignores_invalid_list_param; ignored playlist_prefs_requires_csrf_403, playlist_prefs_rejects_foreign_origin_403, playlist_prefs_without_session_redirects_to_login, playlist_prefs_invalid_remember_400, playlist_prefs_round_trip_shows_state, watch_page_with_remember_off_has_no_history_attrs, watch_page_with_remember_on_keeps_history_attrs; negative no-db asserts in web_watch_routes / web_playlist_routes.
5i-2 (as built): measured which Piped-API responses carry `duration: -1` (unknown, read as "live" by Piped clients) for ordinary uploads against the running binary — endpoints a-f table, first negative samples and the step-2 root cause are in `.agent-tmp/5i2-probe.md`: channel tab, playlist, relatedStreams and feed stream items all come through the vendored extractor's channel-video path whose response is `lockupViewModel`; `map_lockup` (vendor/rustypipe/src/client/response/video_item.rs:727) reads the length only from the first thumbnail overlay badge with no fallback, unlike the classic `map_video` path (`length_text` fallback), so `VideoItem.duration = None` → `-1` in crates/extractor/src/convert/items.rs. The web pinning fix (order_feed / channel is_live must not treat unknown duration as live) is BLOCKED on a STOP-AND-LIST conflict — `StreamItem` has no positive live field, so the existing live-pinning tests' `duration < 0` marker is indistinguishable from RSS unknowns; no code or test changes made, no commit.
5i-3 (as built): lockup items carry real durations — vendored rustypipe patch (record in vendor/rustypipe/PATCHES.md): today's channel-tab/playlist/relatedStreams/feed lockups carry the length text in the new bottom-overlay `badges` array (`thumbnailBadgeViewModel` with `text` + `badgeStyle`), while `map_lockup` (vendor/rustypipe/src/client/response/video_item.rs:773) only read the obsolete first `thumbnail_overlay_badge_view_model` badge, so ordinary uploads became `duration: None` → Piped `-1` ("live"). mod.rs: the two ImageViewOverlay badge fields became `Option` + `#[serde(default)]`, new `ThumbnailBottomOverlayViewModel { badges: Vec<ThumbnailBadges> }` (:745) sharing `ThumbnailBadges.thumbnail_badge_view_model` (`text`, `badge_style: Option<String>`) with the old shape (:736). video_item.rs: free fns before the impl block — `overlay_badges` (:482, old-shape badges before the new ones) and `lockup_overlay_info(&[ImageViewOverlay]) -> (Option<u32>, bool, bool)` (:497): first parseable length wins; live/upcoming only on positive evidence (style contains LIVE / text LIVE|LIVE NOW; style contains UPCOMING / text "upcoming"); a live item gets no duration (stays -1, the Piped convention); `map_lockup` destructures the triple and the playlist branch parses `video_count` from the same badges. convert/items.rs:19 unchanged (`None` → -1). 9 new unit tests for the overlay fns in video_item.rs + new ignored live test file crates/extractor/tests/live_item_durations.rs (channel, playlist, relatedStreams, ≥80% positive + all >0 or -1). Clean-cache re-probe (no-db binary, fresh empty data_dir, 8098): 0 negatives on all six endpoints (a 30/30, b 30/30, c 19/19, d 102/102, e 30/30, f 19/19 + top-level 213) → the 5i-2 negatives were pre-patch persistent-cache entries, not a parser bug; the stale `-1`s on the DB instance self-heal: the feed refresher upserts known rows (crates/db/src/feed_store.rs:219-222 `ON CONFLICT ... DO UPDATE SET payload=...`) and pre-patch L2 rows are served fresh only while younger than the section's fresh TTL (crates/extractor/src/cached_extractor/persistent.rs:71-86,120-127; defaults cache_config.rs:83-108: streams 4 h / stale 5.5 h, channel_tab 30 min / stale 24 h, playlist 30 min, search 10 min). Step-7 condition met (channel+feed negatives 0% ≤ 10%): no web change needed — stream_card (search.rs:96) + item_card (card.rs:124-128) already render the duration badge whenever duration ≥ 0, verified on the live /ui/channel page (30/30 badges, 0 LIVE); per the ruling (option c) web pinning and the live-pinning tests are untouched.
5j-2 (as built): YouTube-style URLs on our own domain (LibRedirect-style host swap) 303-redirect to the existing /ui pages; the Piped JSON API is untouched. New web module `youtube_urls.rs`: `pub fn routes<E>() -> Router<ApiState<E>>`, merged into the /ui router with one `.merge(crate::youtube_urls::routes())` in pages.rs before `.with_state(state)` (`mod youtube_urls;` in lib.rs). Every handler is an `async fn` (axum 0.8 fn-item Handler impls are async-only); a local `redirect()` builds each 303 with `Referrer-Policy: same-origin`, `X-Content-Type-Options: nosniff` and `Cache-Control: no-store` set explicitly on the response (the merged router sits after the /ui security layer, so the headers ride on the response itself); a local `error_page` renders 404/502 pages in the layout; queries parsed via `Query<HashMap<String, String>>`. Routes (all fixed internal paths — no open redirect): `GET /` (new; no handler existed before) → 303 `/ui/`; `GET /watch?v=<id>` (+ `&t=<spec>` and `&list=<id>`): the t spec is parsed by `parse_time_spec` (bare seconds, or h/m/s units, e.g. 90, 90s, 1m30s, 1h2m3s → total seconds capped at 86400; unparsable → param dropped), the list requires a valid playlist id — both percent-encoded — → 303 `/ui/watch?v=...`; `GET /shorts/{id}`, `/live/{id}`, `/embed/{id}`, `/v/{id}` → `/ui/watch?v=`; `GET /playlist?list=<id>` (valid_playlist_id) → `/ui/playlist/<id>`; `GET /results?search_query=<q>` → `/ui/search?q=<truncate_q + percent-encoded>`. Handles: `GET /@<handle>` and `GET /@<handle>/<tab>` (axum `/{handle}` / `/{handle}/{tab}`; the literal first segment must be `@`) resolve through the public extractor's `channel_by_name` (one upstream round trip per request, uncached — same cost as the JSON /user path) → 303 `/ui/channel/<UC id>`; NotFound → HTML 404 in the layout, any other error → 502 page. Colliding API paths: the api `channel` and `user` handlers (channel.rs) now first call `wants_html(&HeaderMap) -> bool` — true only when Accept contains text/html AND not application/json; on HTML, `GET /channel/{id}` 303-redirects to `/ui/channel/<id>` (no id validation in the HTML branch; the JSON branch keeps the existing validation order) and `GET /user/{name}` uses `channel_redirect_for_name` (Ok Some → 303, None → 502 page, NotFound → HTML 404, other → 502); the JSON paths were restructured to return via `.into_response()` and stay byte-identical; no `/c` route exists in the api router, so there is no `/c` branch (reported). 5 unit tests for wants_html at the end of channel.rs. Extension: `youtube-urls` replaces `feed-extras` in crates/api/src/extensions.rs (const, lists, tests); the expected no-db arrays in server's config_extensions_routes.rs are updated to `dash-manifest, music-search, ryd, sponsorblock-relay, web-ui, youtube-urls`. Tests: parse_time_spec + redirect unit tests in youtube_urls.rs; 12 route tests in crates/server/tests/youtube_url_routes.rs (stub extractor, non-ignored; a local `HandleStubExtractor` is used for yt_handle_redirects_to_channel_id because the shared StubExtractor's channel_by_name always NotFound). Real-binary smoke (no-db config on 127.0.0.1:8098, killed afterwards): all 14 redirect kinds 303 to the expected Locations with the three security headers, `/channel/UC...` without Accept stays 200 JSON, with `Accept: text/html` 303.

5k (as built): permanent headless-browser smoke test of the web UI. `tests/browser/ui_smoke.cjs` (CommonJS; puppeteer-core via the runner script, env `RUSTPIPED_BROWSER_RUNNER`, default /work/.browser-tools/run.sh) + Rust wrapper `crates/server/tests/browser_smoke.rs`: builds and launches the debug binary with a no-db config (ephemeral port, data_dir under .agent-tmp), polls GET /healthcheck (240 s timeout), runs the runner with the URL, tears the binary down in a Drop guard regardless of outcome. Nine checks, logged-out flow plus a smoketest login: search_page (19 cards, no console/page/CSP errors), watch_scripts_loaded, watch_plays, watch_seek (seek to 60 s, must continue), keyboard_toggle ('k'), resume_position (localStorage rp:pos:<id>, report-only), sponsorblock_loaded (player-sb.js + /sponsors request), mini_player (boosted nav, #mini-player must advance), mobile_layout (390 px viewport, horizontal overflow, screenshots), history_write (POST /ui/history 204). Two product fixes found by the pre-fix baseline: (1) ui.js on-demand loader broke the deferred script chain when one script errored — the chain is now closed per-script so every player script loads regardless; (2) player.js `shakaReady()` required the shaka polyfill to be an object, but the vendored build exposes it as a function, so the player fell through and the watch page had no `<video>` — detection now accepts an object or function polyfill. Both carry dedicated web unit tests (assets_tests.rs: ui_asset_loads_each_player_script_in_order, player_accepts_function_shaka_polyfill). After the fixes watch_scripts_loaded and sponsorblock_loaded flip FAIL→OK; the rerun shows six checks still failing (watch_plays, watch_seek, keyboard_toggle, resume_position, mini_player, mobile_layout) → `#[ignore = "known_broken: <names>"]` on the wrapper. Evidence + classification in `.agent-tmp/5k-results.md`: a direct-URL probe against the same server and fixed binary plays 0→23.9 s at 1x and 'k' toggles, so the playback/keyboard stall is smoke-flow-specific and unidentified (probing stopped by the time-box); mobile_layout is a known product bug (header overflow, scrollWidth 510 at 390 px), recorded not fixed.

Known gaps (measured in `.agent-tmp/5i2-probe.md`): stream items from the channel tab (30/30), feed (30/30), playlist (102/102) and relatedStreams (20/20) carry duration -1 (unknown) though all samples are ordinary uploads; search items (0/19 negative) and the top-level /streams response (duration 213, livestream false) are correct.

Player roadmap (owner, 2026-11-12):
- 5d-2a: server DASH manifest `GET /x/dash/{id}.mpd` (done, above).
- 5d-2b: Shaka Player vendored (DASH for HD separate video+audio, HLS for live) + CSP edit `media-src 'self' blob: https:` (worker-src not needed, compiled build spawns no workers); native muxed player (5d-1) stays as fallback. (done, above)
- 5d-3 (owner, 2026-11-13): SABR canary live test (live_sabr_canary.rs). SABR/UMP + PO tokens NOT implemented yet; when the canary fails, implement server-side: rustypipe-botguard for PO tokens, patch vendored rustypipe to parse serverAbrStreamingUrl/videoPlaybackUstreamerConfig, SABR->byte-range bridge in our proxy so the DASH manifest keeps working. Never run Google BotGuard in viewers' browsers. Scout facts (2026-11-13): vendored rustypipe 0.11.4 exposes no SABR fields; client order Ios,Tv without botguard; 22 video + 5 audio plain-URL streams up to 2160p.
- 5d-4: SponsorBlock segments + chapters in the player. (done, above)
- 5d-5a: hx-boost navigation + on-demand ui.js player loader (done, above).
- 5d-5b: persistent mini-player (needs hx-preserve + history handling; separate decision). (done, above)

#### Phase 5 backlog (owner decisions, restored 2026-11-13)
- Web UI: playlist page GET /ui/playlist/{id} — search cards already link to /ui/playlist/<list=> (5c-1, crates/web/src/search.rs:80) but no such route exists; build the playlist page and fix the dead link. (done, above)
- Web UI: feed options — hide watched and new-since-last-visit marker (5f polish item; 5e-1 ships only the group-by-channel toggle and live-first ordering). (done, above: 5f-3)
- player.js is over the ~300-line limit (944 lines); split it the next time the player is touched. (5f-1 done, above: player-mini.js split; player.js 944 → 845, still over.)

Notes:
- No-JS fallback: the Ios client returns no muxed streams (spike 1.0), so it must come from HLS or a different client.
- SABR: the Streams model already has `serverAbrStreamingUrl`/`videoPlaybackUstreamerConfig` (always null) — fill when rustypipe is patched.

### 6 — import + packaging
- 6.1 (dropped by owner 2026-11-15; API compatibility only.)
- 6.2 systemd unit + install doc. (done)
  - As-built: `deploy/rustpiped.service` (User=rustpiped, StateDirectory, hardening; `MemoryDenyWriteExecute`/`SystemCallFilter` first to relax on failure), `deploy/config.example.toml` (all sections, 0600 note), `deploy/nginx.example.conf` (TCP + unix-socket note, upstream keepalive, `proxy_buffering off`, `client_max_body_size 2000k`).
  - As-built: `docs/INSTALL.md` (build/install, first user via `create-user`, nginx, backups, graceful stop, troubleshooting trio: db connect, upstream throttling/breaker, stale cache TTLs).
  - As-built: test `deploy_example_config_parses` (server config tests) loads `deploy/config.example.toml` via `CARGO_MANIFEST_DIR`; no key-enumeration test (loader cannot enumerate keys).
  - Fix (as built): the forwarded client address (X-Forwarded-For / X-Real-IP) is used only when `trust_forwarded_for = true` and the TCP peer is private or loopback, reusing `web_session::trusted_peer`; otherwise the peer address, and the shared Unix key for unix-socket connections (no peer IP).
  - Fix (as built): 6 unit tests next to `client_key` (incl. `unix_peer_ignores_forwarded_headers`) + public-peer spoofing route test in the inbound limits tests; one-sentence note in `docs/INSTALL.md` + `deploy/config.example.toml`.
- 6.3 release build. (done)
  - As built: profile is all Cargo defaults (no `[profile.release]` anywhere): opt-level=3, lto=false, codegen-units=256, strip=false, panic=unwind, debug=false; binary `target/release/rustpiped` = 35137208 bytes (35.1 MB), dynamic deps libssl/libcrypto/libz/libbrotli*/libzstd + libc/libm/libgcc_s/ld.
  - As built: live smoke on the release binary — `cargo test --release -p server --test binary_smoke -- --ignored` passes (streams, /ui/watch, dash, search all 200, no crash); manual table on release passes for the no-db and db configs (streams duration 213 / 18 related w/ duration>0, mpd 27 Representations, videoplayback range 206/1024 bytes, search 19, channel 30 w/ duration>0, watch 303→t=90, /@MrBeast 303; db: login 303, /ui/feed 200, POST /ui/history 204); startup 0.227 s to first healthy, RSS ~45.5 MiB; SIGTERM clean stop, port freed.
  - Stack: `WORKER_STACK_SIZE` = 8 MiB (tokio default 2 MiB) — release passes 3a/3b and the 2 MiB debug overflow proof (b245620) is the evidence; no code change.
- 6.4 model: (done) plain-`Vec` list fields (relatedStreams, chapters, tags, ...) accept a missing key or `null` as empty lists via one shared helper `serde_support::null_as_default` (18 fields, 9 structs); serialization stays byte-identical (known gap since 1.1/1.2a).

### 7 — extras (one sub-step each, per the feature table)
- 7a Piped compatibility gaps (from the scout-7 audit; additive only): (done)
  - As built: `/c/{name}` (config.rs) reuses the existing `channel::user` handler — upstream answers JSON (not a 302, the scout-7 table was wrong), so it behaves exactly like `/user/{name}` incl. the 404 `not_found` envelope for unknown names.
  - As built: `/registered/badge` (api/src/piped_compat.rs) — 302 to `https://img.shields.io/badge/Registered%20Users-{count}-blue` + `Cache-Control: public, max-age=30` (upstream ServerLauncher.java:456, GenericHandlers.java:15-21); without a database: 404 `not_found` / "Accounts are not enabled on this instance." (project convention, the upstream 500 envelope is not reproducible — reported); db error → 503.
  - As built: `/opensearch/suggestions` (piped_compat.rs) — JSON `[query, [suggestions]]` (upstream SearchHandlers.opensearchSuggestionsResponse), param `query`, 400 "query is a required parameter" / "query is too long" (>100 chars), `Cache-Control: public, max-age=600`, reuses the extractor `suggestions`.
  - As built: CORS — upstream sends **no** `Access-Control-Allow-*` header anywhere (verified in reference/) and answers every OPTIONS with 200 + empty body (ServerLauncher.java:63); ours now does the same: a `preflight` middleware (piped_compat.rs) answers OPTIONS with 200 empty body except under `/ui`, and is applied on the **final merged router** in server/src/app.rs (after the `/proxy` nest) — an api-router-level layer did not cover web-router paths (empirically: `OPTIONS /anything` stayed 405). `/v1` is unaffected: no ACAO anywhere, matching upstream.
  - As built: `/config` `registrationDisabled` now reflects the real settings (`!(db.is_some() && accounts.registration_enabled)`; no db → `true`), instead of the hard-coded `true`.
  - As built: 10 route tests in server/tests/piped_compat_routes.rs (2 `#[ignore]` need the test database); the only behaviour change is item 5 (no-db instances always reported `registrationDisabled: true` before, which was correct by accident; with a db + registration enabled it is now `false`).
- 7.1 SponsorBlock + dearrow endpoints
- 7.2 RYD
- 7.3 LBRY
- 7.4 captcha
- 7.5 matrix federation
- 7.6 geo restriction + consent cookie
- 7.7 S3 storage (optional)
- 7.8 pubsub (optional; otherwise feed refresh only)
- 7.9 optional single-user 'link YouTube account' via rustypipe userdata (off by default, ban-risk warning in docs and UI).
- 7.x optional native TLS (rustls) + HTTP/2, then optional HTTP/3 via quinn/h3 behind a cargo feature (only for installs without a reverse proxy).

## Decisions (2026-11-04)

### Extended API (on top of the Piped-compatible API)
- Rules: only ADD fields to existing responses (never change or remove a field, its type or meaning); new routes live under /x/; /config gets an "extensions" list so clients can detect features.
- Relays (cached, keep all client traffic on our domain): SponsorBlock, DeArrow, ReturnYouTubeDislike.
- LibreTube sync server API (the 34 v1/ routes from # Inventory: API routes) with phase 4; LibreTube calls /meta as an absolute path, so host it at a host root or subdomain.
- Server-generated DASH manifest /x/dash/{videoId}.mpd with phase 5 (shared by our web player and the fork).
- Better feed: paging, filters (hide shorts, hide watched, subscription groups), batch /x/streams?ids=.
- Local recommendations /x/recommendations: related videos of recent watches + subscription uploads, ranked (suggested by several watches, frequently watched channels, newer first), watched removed, some variety. No YouTube-login recommendations.
- Smaller: transcript endpoint, admin health/metrics. No push notifications.

`/config` lists the non-upstream capability groups in an `extensions` key
(as of 5j-2): `dash-manifest` (`/x/dash/{videoId}`), `history`
(`/x/history*`), `ltsync-v1` (`/meta`, `/v1/*`), `music-search` (`/search`
music filters), `playlist-prefs` (`/x/playlist-prefs*`), `ryd` (dislikes
merged into `/streams/{videoId}`, only when the ryd section is enabled),
`sponsorblock-relay` (`/sponsors/{videoId}`), `subscriptions-io`
(`/x/import/subscriptions`, `/x/export/subscriptions`), `web-ui` (`/ui*`),
`youtube-urls` (YouTube-style URLs redirect to `/ui*`; `feed-extras` was
removed with 5j-2).
`history`, `ltsync-v1`, `playlist-prefs` and `subscriptions-io` are omitted
when no database is configured; `ryd` is omitted when its section is
disabled. A new extension must add its name to this list AND to the const
list in `crates/api/src/extensions.rs` (the single source of truth that the
`extensions` key is built from).

### YouTube politeness
- Extractor decorators: Cached(RateLimited(RustyPipe)), same trait. moka in memory (TTL + size + request coalescing), governor for outbound rate (steady rate + burst + concurrency cap); separate looser limit for media bytes.
- TTLs: streams until link expire minus a margin (~5h of ~6h); video details hours-days; channel 15-60 min; playlists 30 min+; search and comments 5-15 min; suggestions and trending 1 h; not-found/unavailable a few minutes; images long Cache-Control. Cache keys include language/region if those are added.
- On 429 / bot-check / login-required: exponential backoff, short circuit breaker, serve stale cache (stale-if-error).
- One stable client identity: one shared HTTP client (HTTP/2, connection reuse), rustypipe storage in data_dir, no user-agent rotation.
- Inbound: per-IP limits in a [limits] config section, strictest on search; optional concurrent-stream cap per IP in the proxy.
- Phase 4: durable metadata cache in Postgres; subscription feed via channel RSS (/feeds/videos.xml?channel_id=) for subscribed channels only, with jitter and activity-based cadence. 4c-4a added the `channel_feed_state` and `feed_items` tables (jsonb payload, bigint millisecond epochs) plus the per-channel refresh-state functions (list/ensure/claim/finish/delete); the refresher follows. 4c-4b added the stored-feed-item functions: upsert with per-channel trim to 50, latest items per channel, and the 30-day retention delete. 4c-4c added the RSS channel-feed module (feed_rss.rs): a roxmltree-based parser for the YouTube Atom feed (valid video ids only, capped at 100 entries) plus a bounded reqwest fetcher (30 s timeout, 2 MiB body cap) with local-listener tests. 4c-4d-1 added refresh_channel (feed_refresh.rs): the Atom RSS feed is only a change detector, the extractor's channel page is fetched at most once when the RSS surfaces an id the channel has not stored, and its videos are stored as JSON feed rows newest-first (cap 200). 4c-4d-2a added an `Extractor` impl for `Arc<E>` so one extractor instance can be shared between the app and background tasks. 4c-4d-2 added the background feed refresher (feed_refresh_loop.rs): a detached loop ticking every 60 s, one refresh cycle per tick claiming up to 50 due channels and refreshing at most 4 concurrently with a per-channel timeout, plus a maintenance pass (ensure feed state for subscribed channels, delete unsubscribed state, 30-day retention prune) on every 10th tick, started from main.rs only when a database is configured. 4c-4e-1 added `recently_refreshed_channel_ids` in feed_store.rs (the stored feed is trusted only for channels refreshed recently). 4c-4e-2 added the stored read path (feed_stored.rs in the api crate): the authenticated /feed and /feed/rss serve the stored items of channels refreshed within 24 h and take the unchanged live path for the rest, with the complete live feed on any database error; unauthenticated feeds and no-database instances are unchanged. 4d-2 login rate limiting (as built): an in-memory limiter (login_limit.rs) counts failures per account name (10 / 15 min, case-insensitive) and per public client address (100; register 20 per address), answering 429 with a Retry-After before any lookup or hashing; success clears the name counter, accounts-disabled stays 404 first, unknown accounts fail like wrong passwords, private and unknown peers are not address-limited, and the map is bounded (10 000 keys, oldest window evicted).
  - 4c-3a: added the metadata_cache table (service, kind, cache_key, payload jsonb, fetched_at) for streams, channels, channels-by-name and playlists; wiring follows in 4c-3b.
  - 4c-3b: wired the optional Postgres L2 behind CachedExtractor for stream/channel/channel_by_name/playlist: fresh row served on L1 miss, stale row (up to 7 days) on Upstream/Throttled, db failures never fail or slow a request.
  - 4c-3c: prunes metadata_cache rows older than 7 days at startup and every 6 hours when a database is configured.

### Server and deployment
- Unix socket listen, nginx example (unix socket, upstream keepalive, proxy_buffering off), reqwest HTTP/2 on by default.
- Phase 7: optional native TLS + HTTP/2, then optional HTTP/3 (quinn/h3) behind a cargo feature.

### Phase 4 additions
- [done] A `service` column (youtube now, twitch later) on subscriptions, caches and history from the start.
- Encrypted per-user token storage (Twitch chat token, Twitch session token).

### Player and site features (phase 5)
- Player: chapters on the seek bar, storyboard hover previews, SponsorBlock auto-skip per category + DeArrow titles, loudness normalization (if rustypipe exposes loudness), auto-translated subtitles, audio-only mode, resume / mark watched / hide watched, picture-in-picture, speed, keyboard shortcuts, sleep timer.
- Site: YouTube-style URLs on our domain (/watch?v=, /shorts/{id}, /@handle, /channel/{id}, /playlist?list=) so redirect extensions work; clickable timestamps and links in descriptions and comments; audio download (no video muxing at first); subscriptions RSS /feed/rss; import/export in Piped, NewPipe and FreeTube formats; installable PWA.
- YouTube live chat READ-ONLY: one shared server-side poller per live stream (live_chat/get_live_chat at YouTube's requested interval), chat replay for past streams, emojis proxied, super chats / memberships / polls shown read-only. No sending on YouTube.

### Phase 7: Twitch (extended API and our web UI only)
- Own extractor (GQL playback access token -> HLS for live and VODs; streamlink's Twitch plugin as reference); proxy host entries (ttvnw.net, jtvnw.net); live status in one combined YouTube + Twitch subscription feed.
- Chat relay through our server: anonymous read-only; logged-in sending via the OAuth device-code flow (admin registers a client id; chat-only scopes).
- Chat features: Twitch emotes (proxied), sending emotes, badges, sub/gift/raid notices, BTTV/FFZ/7TV emote relays. Maybe: read-only polls/predictions (internal API, brittle). Not possible: voting, channel points.
- Ad-free subscriber viewing: a SEPARATE opt-in "Twitch session token" (the twitch.tv auth-token cookie, as streamlink uses), stored encrypted, with a UI warning: unofficial, may break, full account access, trusted instance only. Playback tokens of logged-in users are cached per user, never shared.
- Clips, VODs with chat replay, low-latency toggle, theater mode. No ad filtering.
- Later optional: mod actions (owner decision 2026-11-04). (restored by plan audit)

### Fork session (LibreTube-AI, after the rewrite)
- Revert e7812c76b ("remove support for using Piped") and abd907390 ("remove Piped proxy URL rewriting"); resolve the 3 conflicts (PreferenceHelper.kt, DataManagementSettings.kt, account_settings.xml); Piped vs NewPipe as a setting; the proxy rewrite must keep the proxy URL's path prefix (/proxy). Later: use the extended API (relays, sync, DASH, recommendations).

### Known issues
- FIXED in 3.8p (vendored rustypipe patch, `vendor/rustypipe/PATCHES.md`): `playlist()` failed on ALL playlists with `InvalidData("itemSectionRenderer empty")` — now fixed by a fallback continuation request; channel playlists tab returned 0 items — fixed by the tab-rename patch; both sets of tests un-parked and passing live (regular playlist test data changed to PLbZIPy20-1pN7mqjckepWF78ndb6ci_qi, which has >= 101 items so a next page exists).

### Phase 4 account routes
- 4.3b routes (Piped-compatible): POST /register {username,password} -> {"token"}; POST /login same body -> {"token"}; POST /logout (token in Authorization header) -> {"message":"ok"}; POST /user/delete {password} + token -> {"username"}.
- Token travels raw in the `Authorization` header; a leading "Bearer " prefix (case-insensitive) is also accepted; empty is rejected.
- Usernames lowercased on register and login; db unique index is case-insensitive anyway.
- Account routes and all later /user/* (authenticated user data) routes answer `{"error": "<text>", "message": "<text>"}` (same text in both fields) because LibreTube displays the `error` field; other routes keep the {"error": kind, "message": text} shape. The exact account-route texts: 400 "This instance has registrations disabled."; 400 "The username you have used is already taken."; 400 "Invalid request sent." (missing/blank field or invalid JSON) or the crates/auth validation message; 401 "The username or password you have entered is incorrect." (login failure, wrong password on delete); 401 "An invalid Session ID was provided." (missing/unknown/expired token); 404 "Accounts are not enabled on this instance." on all four routes when no database is configured.
- Login for an unknown user still runs auth::dummy_verify; all argon2 work runs in tokio::task::spawn_blocking.
- Account routes get no Cache-Control: the middleware only sets it on known public 2xx paths.
- Tests: token_from_headers unit tests in crates/api/src/accounts_tests.rs; HTTP tests in crates/server/tests/accounts_routes.rs through the existing server::app::app_with_database (config-derived accounts settings + `Option<db::Db>`); ignored db tests use TestDb (`.agent-db-url`).
- First-account bootstrap is 4.3c, not this step.

### Phase 4 first account
- The first account is created on the host with `rustpiped create-user <username> [--admin]`; the password is read from stdin (one line, trailing newline stripped) and is never accepted as an argument or env var.
- It uses the same validation as /register (auth::validate_username/validate_password, error strings as is), lowercases the username, hashes with argon2id in spawn_blocking, and checks duplicates via db::create_user (UsernameTaken -> "username already taken"). It requires `[db] database_url` in the config; otherwise a short message and exit 1.
- The subcommand does not start the server and never logs or prints the password, hash or a connection URL; the only stdout is `created user <name>`.
- clap is already a workspace dependency (used by the binary), so cli::parse_args is built on clap::Command::try_get_matches_from over &[String] (pure, testable; the Err is the usage string). `--config` stays a global flag and works with the subcommand in either position.
- The password is echoed when typed into a terminal (no echo-suppression dependency); piping (`printf '%s\n' "$PW" | rustpiped create-user alice --admin`) is the recommended way.

### Phase 4 subscriptions
- Table `subscriptions(user_id uuid references users on delete cascade, service text not null default 'youtube', channel_id text not null, name text, avatar_url text, verified boolean not null default false, created_at timestamptz not null default now(), primary key (user_id, service, channel_id))` + index on (user_id, service).
- Routes: POST /subscribe and /unsubscribe (body {"channelId": ...}, idempotent, 400 on missing/invalid id), GET /subscribed?channelId= ({"subscribed": bool}), GET /subscriptions, POST /import?override=true|false (JSON array, override deletes existing first, invalid ids skipped, max 10000), GET+POST /subscriptions/unauthenticated (no account, same item shape, max 500). Auth routes use the existing raw-token Authorization header (401 invalid session, 404 when the db is disabled); all auth routes answer 404 "Accounts are not enabled on this instance." without a db.
- Item shape {"url": "/channel/<id>", "name", "avatar" or null, "verified"}; list sorted by name case-insensitively, stable.
- Lazy metadata snapshot: rows with a NULL name are resolved through the cached channel fetch (concurrency 4, 3 s timeout each); success is persisted to the row; a failed fetch only affects that one response (name = channel id, verified false) and is retried on the next call. /subscribe does not fetch; /import stores ids only; the unauthenticated variant uses the same resolver without persistence.
- Channel id validation is a pure function: 24 chars, starts "UC", then [A-Za-z0-9_-]; reused by both subscribe and import paths.

## Phase 4 feed (4a-2)

- Feed is generated on demand per request: each subscribed channel's uploads are fetched through the extractor (first page of the channel's Videos tab) and cached per channel in a moka future cache held in ApiState (key = channel id, TTL 15 min, max 5000); failures are skipped per channel, all failed → 200 `[]`.
- Fetching: per-channel timeout 4 s, concurrency 6, single-flight coalescing via the cache's `try_get_with`; durable per-channel refresh is deferred to 4c.
- Routes: GET /feed?authToken= (Authorization header fallback), GET /feed/rss?authToken=&filter=, GET+POST /feed/unauthenticated (?channels= comma list or JSON array body; max 500 ids, invalid skipped), GET /feed/unauthenticated/rss?channels=&filter=; filter "videos" (not shorts) / "shorts" (only) / anything else = all; JSON caps at 500 items, RSS at the newest 100.
- Items reuse the model StreamItem with thumbnails/avatars proxy-rewritten like other lists; Cache-Control private (auth) / public, s-maxage=120 (unauth); RSS is hand-built Atom (application/atom+xml) with a pure XML escaping function.

### Phase 4 playlists (4a-3)
- Storage: `playlists(id uuid pk default gen_random_uuid(), user_id references users on delete cascade, service default 'youtube', name, description default '', created_at, updated_at)` + `playlist_videos(playlist_id references playlists on delete cascade, position integer, video_id, title, uploader_name, uploader_url, thumbnail_url, duration bigint, added_at, pk (playlist_id, position))`; positions are dense — remove/clear delete + renumber in one transaction.
- Routes (auth via the raw-token Authorization header; 404 "Accounts are not enabled on this instance." without a db, 401 invalid session when unauthenticated with a db): GET /user/playlists → items {"id","name","shortDescription","thumbnail" (skipped when null),"videos"} in creation order; POST /user/playlists/create {"name"} (trimmed 1..=100 else 400) → {"playlistId"}; POST /user/playlists/rename, delete, clear → {"message":"ok"}; PATCH /user/playlists/description (max 1000 chars); POST /user/playlists/add {"playlistId","videoId"} or {"playlistId","videoIds":[...]} (valid 11-char ids, duplicates allowed, max 5000 → 400); POST /user/playlists/remove {"playlistId","index"} 0-based, missing/out-of-range → 400. Foreign or missing playlists answer an identical 404 "Playlist not found." so other users' ids are never revealed.
- Public branch: GET /playlists/{id} when the id parses as a UUID → stored playlist {"name","thumbnailUrl","description","bannerUrl":null,"nextpage":null,"uploader": owner username,"uploaderUrl":null,"uploaderAvatar":null,"videos": count,"relatedStreams":[stream items]}, unauthenticated; non-UUID ids keep the extractor path; /nextpage/playlists/{uuid} → empty page {nextpage:null, relatedStreams:[]}. Stream items: url /watch?v=<id>, type "stream", title falls back to the id, duration/views/uploaded -1, no avatar; the playlist thumbnail is the first video's.
- Add is best-effort snapshot through the extractor (concurrency 6, 4 s timeout per video); failures store NULL metadata.
- /import/playlist accepts either an object {"playlistName","videoIds"} or an array [{"name","videos":[...]}] (first entry); entries are bare ids, https://youtu.be/<id> or https://www.youtube.com/watch?v=<id> URLs (others skipped); missing name → 400; creates the playlist then adds the ids; returns the first playlistId.
- Channel groups move to 4b.
- Tests: unit tests in crates/api (name trimming, import parsing, public build); route tests in crates/server/tests/playlists_routes.rs (2 plain no-db 404s + 6 ignored DB tests through common/accounts.rs); fake 11-char video ids, extractor stub returns nothing.

### Phase 4 history (4a-4)
- Logged-in users only (same 404-without-db / 401 semantics as the other account routes); ON by default; per-user switch `users.history_enabled` (existing column, default true); when off, POST recording is a no-op but still returns success; existing rows are kept until cleared.
- Storage: `watch_history(user_id references users on delete cascade, service text default 'youtube', video_id, title, uploader_name, uploader_url, thumbnail_url, duration bigint, position_seconds bigint default 0, watched_at timestamptz, pk (user_id, service, video_id))` + index (user_id, watched_at desc); all numeric columns bigint (i64 binds need INT8).
- One row per (user, service, video): upsert, latest wins; position clamped to 0..=duration when duration is known; watched_at = record time.
- Routes, in the /x/ extension namespace, registered directly in config.rs (the API router is merged at the server root, so the served paths are exactly these): GET /x/history?limit=&before=<epoch millis> → {"items":[stream-item fields (camelCase) + "position" (seconds) + "watchedAt" (epoch millis)],"nextBefore"} (limit default 50, max 200; nextBefore = last item's watchedAt only when the page is full, else null); POST /x/history {"videoId"} → {"message":"ok"} — best-effort snapshot through the extractor (4 s timeout), failures store null title/duration; thumbnails/avatars proxy-rewritten; only valid 11-char video ids.
- DELETE /x/history/{videoId} and DELETE /x/history → {"message":"ok"} (idempotent); GET /x/history/settings → {"enabled":bool}; PUT /x/history/settings {"enabled":bool} → {"message":"ok"}.
- /x/playlist-prefs (4c-2): the per-playlist remember-positions flag — GET /x/playlist-prefs lists the user's rows as camelCase `{playlistId, rememberPositions}` in playlistId order (a missing row means remember), PUT /x/playlist-prefs/{playlistId} upserts it, DELETE /x/playlist-prefs/{playlistId} removes it idempotently; same auth/no-db semantics as /x/history.
- Tests: pure unit tests in crates/api (limit/before parsing, position clamping, settings parsing); ignored db round trip in crates/db; route tests in crates/server/tests/history_routes.rs — 1 plain no-db 404 (all 6 routes) + 6 ignored DB tests (record+list+paging, disabled no-op, user isolation, delete one/clear all, settings round trip, unauthenticated 401); all standard checks green.

### Phase 4 LibreTube sync API (4b)
- /meta and /v1 routes live at the server root next to the Piped API. They share ONE identity system with Piped: same users, same opaque session tokens (hashed in the db, with expiry and revocation), same argon2id, same registration config flag (default OFF). The response field is named "jwt" only because the client expects it; the value is our opaque token.
- /v1 errors are short text/plain bodies (the client shows them raw): 401 bad/missing token, 404 not found, 400 bad input, 409 conflict, 403 registration disabled. Account routes of the Piped API keep their {error,message} JSON.
- Both slash forms are accepted for every collection route.
- Split: 4b-1 = /meta, /v1/account/*, /v1/subscriptions[/], /v1/subscriptions/groups/*. 4b-2 = /v1/playlists, /v1/watch_history, /v1/playlist_bookmarks.
- Reuse: the 4b-1 routes call the SAME account logic (create_account, check_password in crates/api/src/accounts.rs) as the Piped register/login/delete handlers; call it, don't reimplement it, and keep the Piped behaviour and tests unchanged.

#### 4b-1 contract
Auth: header `Authorization: <token>` (raw token; also accept "Bearer <token>"). Register/login return {"jwt":"<token>"}. Register/login/delete bodies use "name" (not "username") and "password". JSON field names are snake_case. Unknown keys are ignored by the client; required fields must always be present.
- GET /meta -> {"api":{"libretube-sync":"1.0.0"},"version":"<crate version>","capabilities":{"oidc":false}} (no auth)
- POST /v1/account/register {name,password} -> {"jwt"}; POST /v1/account/login {name,password} -> {"jwt"}; DELETE /v1/account/delete with JSON body {password} -> 200 empty body.
- Subscriptions: GET /v1/subscriptions/ -> [Channel]; GET /v1/subscriptions/{channel_id} -> Channel (404 when not subscribed); PUT /v1/subscriptions/ with body Channel (upsert); DELETE /v1/subscriptions/{channel_id}. Channel = {id (UC...),name,avatar (nullable),verified (bool)}. The implementation also keeps POST /v1/subscriptions/ {channelId} (subscribe) and PUT /v1/subscriptions/{channelId} {name} (rename, keeps avatar/verified) as additional routes; PUT /v1/subscriptions/ is the contract's upsert.
- Groups: POST /v1/subscriptions/groups/ {id:"",title} -> {id,title} (server generates the uuid); GET /v1/subscriptions/groups/ -> [{"group":{id,title},"channels":[Channel]}]; GET /v1/subscriptions/groups/{gid} -> same shape for one; PATCH /v1/subscriptions/groups/{gid} {id,title} -> {id,title}; DELETE /v1/subscriptions/groups/{gid}; PUT /v1/subscriptions/groups/{gid}/channels/{channel_id} (channel must be one of the user's subscriptions, else 404); DELETE /v1/subscriptions/groups/{gid}/channels/{channel_id}. Unsubscribing removes the channel from all groups (cascade).

#### 4b-2 contract (done)
- Playlists: GET /v1/playlists/ -> [Playlist]; POST /v1/playlists/ {description,title,thumbnail_url?} -> Playlist; GET /v1/playlists/{id} -> {"playlist":Playlist,"videos":[CreateVideo]}; PATCH /v1/playlists/{id}; DELETE /v1/playlists/{id}; POST /v1/playlists/{id}/videos (body = JSON ARRAY of CreateVideo, appends); DELETE /v1/playlists/{id}/videos/{video_id} (first occurrence). Playlist = {id,title,description,thumbnail_url (nullable),video_count}. CreateVideo = {id (11 chars),title,thumbnail_url,duration (seconds, -1 if unknown),upload_date (epoch millis),uploader:Channel}.
- Watch history: PUT /v1/watch_history/ {"metadata":WatchHistoryItem,"video":CreateVideo} (upsert by video id; no-op returning the body when the user's history_enabled is off); PATCH /v1/watch_history/{video_id} body WatchHistoryItem -> 200; GET /v1/watch_history/{video_id} -> {"metadata","video"} (404 if absent); GET /v1/watch_history/?page=&page_size=&state= newest first by added_date (offset=(max(page,1)-1)*page_size; default page_size 20, max 100); DELETE /v1/watch_history/{video_id}; DELETE /v1/watch_history/ (clear all). WatchHistoryItem = {added_date (epoch millis), watched_state ("planned"|"watching"|"completed"|"dropped"), position_millis (nullable)}.
- Playlist bookmarks: GET /v1/playlist_bookmarks/; GET /v1/playlist_bookmarks/{public_playlist_id}; POST /v1/playlist_bookmarks/ body ExtendedPublicPlaylist; DELETE /v1/playlist_bookmarks/{public_playlist_id}. ExtendedPublicPlaylist = {"playlist":{id,title,description,thumbnail_url?,video_count?},"uploader":Channel}.
- [done] schema extensions for 4b-2 (4b-2a): playlist videos carry uploader channel id/name/avatar/verified and upload_date (epoch millis); watch history carries watched_state, position in milliseconds and added_date; playlist_bookmarks table; the v1 watch-history PUT respects users.history_enabled.

### Phase 4 LibreTube sync API (4b-2)
- Migration 20261109000004 extends the existing Piped tables plus one new table: `playlists` gains thumbnail_url; `playlist_videos` gains uploader_channel_id/uploader_avatar/uploader_verified + upload_date (bigint); `watch_history` gains watched_state (check over the four states, default 'watching'), position_millis (bigint), uploader_channel_id/uploader_avatar/uploader_verified + upload_date; new `playlist_bookmarks` table (user, service, playlist_id pk; title/description/thumbnail_url/video_count, uploader fields, added_at with a per-user desc index).
- Three route families, /v1, same auth/error/slash-form conventions as 4b-1: playlists (list/create/get/patch/delete + POST /{id}/videos append, body = JSON array of CreateVideo; DELETE /{id}/videos/{video_id}), watch history (PUT / upsert, PATCH/GET/DELETE /{video_id}, GET / list with page/page_size/state, DELETE / clear all), playlist bookmarks (GET /, GET /{public_playlist_id}, POST / upsert, DELETE /{public_playlist_id}). Both slash forms accepted everywhere.
- Playlist list and get order videos oldest first (stored order, i.e. append order). The stored playlist thumbnail falls back to the first video's thumbnail when the playlist has no thumbnail of its own.
- Deletes are idempotent: DELETE /v1/watch_history/{video_id}, DELETE /v1/watch_history/ and DELETE /v1/playlist_bookmarks/{public_playlist_id} all return 200 when the row is absent; DELETE /v1/playlists/{id}/videos/{video_id} is the exception and returns 404 "Video not found." when the video is not in the playlist.
- PUT /v1/watch_history/ respects users.history_enabled (off → no-op, success response); PATCH and the deletes do not check the switch. The list uses page_window (page <1 → 1, page_size default 20 / max 100, offset=(page-1)*limit) and newest-first added_date ordering; the optional state filter takes one of planned/watching/completed/dropped.
- Missing stored fields fall back to defaults on the way out: title "", thumbnail_url "", duration -1, upload_date 0, uploader id/name "".
- Legacy Piped /x/history rows (watch_history table) are readable through the v1 history routes: watched_state "watching", position_millis = position_seconds * 1000 (null when position_seconds is 0), added_date = the epoch-millis of watched_at.
- Bookmark playlist-id rule: the public playlist id is playlist.id from the request body (upsert key); the path parameter on GET/DELETE must match that id. Playlist id validation (valid_public_playlist_id) is local to the bookmarks routes.
- Shared v1 video field limits (crates/api/src/ltsync/playlists.rs, checked on the playlist-append and watch-history-PUT routes, chars counted via .chars().count(), values exactly at the limit accepted): title ≤ 1000, thumbnail_url ≤ 2048, avatar ≤ 2048, uploader name ≤ 200, uploader id ≤ 64; 400 "Invalid request sent." otherwise.
- The LtChannel type (id/name/avatar/verified) is defined once in subscriptions.rs and shared by the subscription, playlist, watch-history and bookmark routes; its JSON is unchanged.
- Subscription extras beyond the 4b-1 contract: POST /v1/subscriptions/ {channelId} subscribes, PUT /v1/subscriptions/{channelId} {name} renames (keeps avatar/verified); list/get return both the bare id and the legacy url form (url = "UC...").
- Compatibility policy: additive-only — 4b-2 reuses the stored rows of the Piped routes (playlist_v1_videos, watch_history) and never changes the Piped JSON shapes or behaviour.
- The added_date field on the watch-history PUT and PATCH routes is bounded to 0..=253402300799000 ms (epoch millis through 9999-12-31); values outside the range get a 400 "Invalid request sent."

### 5i-1 web UI fixes (as built)
- Shared live rule: `stream_kind(live: bool, duration: i64)` in crates/web/src/card.rs (re-exported from lib.rs) returns Live only on a positive live flag, else Video; `stream_card` (search.rs, serving feed/channel/playlist cards) uses it — an unknown duration (-1) alone is no longer live. Pinning (order_feed, channel is_live) is position-only and unchanged; JSON APIs (/feed, /x, /v1) unchanged.
- /ui/playlist/{id}: page already mapped Err(ExtractError::NotFound) to the HTML 404 page (playlist.rs); the /more fragment now does the same (playlist_more NotFound arm → `fragment_not_found()`, 404 "Playlist not found."). JSON playlist routes unchanged. Note: a dead playlist whose extractor reports Unavailable still yields 502 — extractor behavior, out of 5i-1 scope.

### Feed refresh (4c-4) as built
- Debug-build stack note: `refresh_once` must keep one uniform 4-way `join!` per batch — separate 1/2/3/4-way arms instantiated their own poll state machines (each embedding full channel refresh futures, ~115 KiB), so the poll frame (~924 KiB) overflowed the 2 MiB worker stack on the first tick; the uniform-4 join! shrinks it to ~29 KiB per cycle.
- Regression test: `crates/server/tests/feed_refresh_task.rs` (`feed_refresh_task_runs_on_default_worker_stack`, ignored, real extractor chain; aborts pre-fix with SIGABRT "stack overflow", passes post-fix).
- RSS is only a change detector; the full feed items come from the extractor's channel page.

### dead-channels (as built)
- Deleted/terminated channels and deleted playlists now classify as not-found: the refresher maps RSS 404 and the extractor's `ExtractError::NotFound` (rustypipe already yields it for terminated channels and deleted-playlist alerts) to `RefreshError::NotFound`; everything else stays `RefreshError::Extractor`. No extractor change was needed.
- Feed store: migration adds `gone_count int` and `gone_since timestamptz` to `channel_feed_state`; `record_gone_channel` bumps the count (stamping `gone_since` once) and at 3+ strikes holds the channel 24 h (`interval_secs` 86400, `next_refresh_at` = now + 24 h with jitter); `finish_channel_refresh` resets both on a successful refresh. The refresher loop records instead of finishing on NotFound; subscribe/import never extract, so they cannot fail on gone channels.
- Subscriptions UI: `gone_channel_ids` (threshold 3+) feeds `SubscriptionRow.gone`, rendered as an "Unavailable" badge (`sub-unavailable` in app.css). API: deleted playlists answer 404 JSON, not 502. Playlist RSS links are absolute on the configured public URL (`public_url` config → `public_url::base()` → `rss_playlist_feed`); the pre-existing `rss_playlist_links_use_public_url` expectation moved from the proxy base to the public base.

### review-fix (as built)
- The Piped compat middleware no longer shadows the proxy's own CORS preflight (crates/api/src/piped_compat.rs: the empty-200 OPTIONS layer skips `/proxy` and `/proxy/*`, which keep `access-control-allow-origin: *`; full-app tests `proxy_preflight_keeps_proxy_cors_headers` and `api_preflight_still_empty_200` in crates/server/tests/piped_compat_routes.rs).
- All outgoing HTTP clients now have connect (10 s)/read (30 s) timeouts and redirect policies stopping at 5 hops: the proxy client (crates/proxy/src/http_client.rs) follows only `https` hosts under `ProxyConfig.allowed_domains` via the pure `redirect_allowed(&Url, &[String]) -> bool` (4 unit tests), and the shared relay/RSS client (crates/relay/src/http.rs `base_client`) stays on `https` only; RYD keeps its per-request `ryd_timeout_ms`.
- `[rate_limit]` validation (crates/server/src/server_config.rs): `requests_per_second`, `burst`, `max_concurrent` and `backoff_initial_secs` must be at least 1, and `backoff_max_secs` at least `backoff_initial_secs`; config.example.toml now documents the per-field ranges. The background refresher ticks every 60 s, claims up to 50 channels per cycle, refreshes at most 4 concurrently with a 60 s per-channel timeout, and runs only when a database is configured. Per-channel refresh interval: 30 min initial, halving to 15 min when a new video was found, otherwise growing x1.5 up to 6 h, with 0-20% jitter. Maintenance runs about every 10 minutes: ensure feed state for subscribed channels, prune unsubscribed state, keep feed items 30 days, cap 50 items per channel. Read path: authenticated /feed and /feed/rss serve stored items for channels refreshed within 24 hours, the unchanged live path otherwise and on any database error; unauthenticated feeds are unchanged; the read path never writes.
- 5k-fix (as built): mobile_layout now passes — `.site-search input` gets `min-width: 0` and a `@media (max-width: 600px)` block shrinks the header gap/padding so it fits 390 px (app.css). Also kept: player.js `beginPlayback(media)` auto-start (muted retry + `.player-unmute` control) so the watch page starts playing on load — the original root cause of watch_plays `advanced=no` in a fresh context. The other 5 checks (watch_plays, watch_seek, keyboard_toggle, resume_position, mini_player) still fail in the smoke flow: the video is un-paused yet `currentTime` is frozen in the check windows and 'k' does not toggle; a fresh-context probe plays fine, so the stall is smoke-flow-specific. Left in `#[ignore = "known_broken: ..."]`; per-check evidence in `.agent-tmp/5kfix-findings.md` (section "part 2 open").

### behind-nginx (as built)
- One client-address rule: `client_addr::resolve(peer, headers, trust_extra)` in crates/api/src/client_addr.rs (Unix marker `UnixPeer` inserted by the server for socket connections; `PeerAddr` extractor). A Unix-socket or loopback TCP peer is always a trusted local proxy; non-loopback TCP peers need `trust_forwarded_for`. Client = `X-Real-IP` (parseable) else last `X-Forwarded-For` entry else the peer's own address; unresolvable → one shared "unknown" bucket. Login/registration and inbound limits now count the resolved address (the old private-peer exemption and the `Peer::Unix` limiter key are gone); `Secure` cookie and origin checks use the same trust.
- deploy/nginx.example.conf: Unix-socket upstream by default (TCP commented), forwarded headers, `proxy_cache` for `/proxy/` image paths only — never `videoplayback` or rewritten manifests; docs/INSTALL.md and config.example.toml comments updated to the same rule.

### cleanup-1 (as built)
- RSS/Atom absolute links: `rss_playlist_feed` channel link is `{public_url_proxy_base}/playlist?list={id}` and `atom_feed`/`atom_entry` take the public base, so every atom `<link>` and `<id>` is absolute on it (crates/api/src/feed_rss.rs, feed.rs passes `state.public_url` at both call sites); unit tests in feed_rss_tests.rs and the `rss_playlist_links_use_public_url` route test.
- Deleted-playlist 404: the extractor's `playlist` path maps the vendored `ExtractionError::BadRequest` (YouTube's HTTP 400 answer for a missing playlist; `NotFound` was already mapped) to `ExtractError::NotFound` — playlist call site only, other paths unchanged; stub test `playlist_not_found_returns_404` (`/playlists/notfound` → 404).
- `/c/{name}` success answers `Cache-Control: public, max-age=600` like upstream (crates/api/src/channel.rs); expired sessions are deleted in the periodic cache sweep (`sweep_once`) and a per-user cap of 50 (`MAX_USER_SESSIONS`) deletes the oldest sessions on every new one (login never fails for it); player.js `beginPlayback` `var` → `const`/`let`.

### sources-2b2a (as built)
- Twitch follows: `resolve_logins` (crates/sources/src/twitch.rs) resolves pasted channel
  logins to ids via the Kraken users endpoint in 50-id batches, input order, deduped,
  unreachable/failed batch → `Err` so nothing is stored; `POST /x/import/twitch`
  (crates/api/src/x_twitch.rs, session required, ≤500 entries → 400, `{"added":n,
  "existing":n,"notFound":[...]}`, `added` = committed this request) + web paste form.
- Storage/matching: follows are `subscriptions` rows `service='twitch'`
  (`subscribe_twitch(user_id, channel_id, name, handle)`); new migration
  `20261122000001_subscriptions_handle.sql` adds `subscriptions.handle` (Twitch display
  name, NULL for YouTube); `x_feed` upsert and queries now match `(service, channel_id)`
  together, so the same id under two services stays two feeds; feed-store `channels`
  accepts `youtube:`/`twitch:` prefixes (crates/db/src/x_feed.rs).
- `DELETE /x/subscriptions/{service}/{id}` (session): 404 unknown user, 400 empty id/bad
  service, idempotent 204. Piped `/subscriptions` and import/export stay YouTube-only
  (`service='youtube'` filters); `/x/subscriptions` and the web page list both services
  with a Service column, live badge and per-service unfollow; `/config` extensions
  unchanged.
- review-fix: /proxy preflight no longer shadowed; shared HTTP client timeouts (10 s/30 s) + redirect policy (5 hops; proxy: https under allowed domains); `[rate_limit]` validation (zeros and backoff_max < initial rejected)

### twitch-live-playback (as built)
- `TwitchSource::playback(login)`: GQL `PlaybackAccessToken` (+ the same query's `user.stream`
  for title/game/viewers/createdAt) → usher master URL (token, sig, allow_source,
  allow_audio_only, fast_bread, p, supported_codecs) → `LivePlayback { metadata, master_url,
  master, variants }`; offline is `Unavailable`, unknown `NotFound`, never a panic. Unit tests
  use inline recorded fixtures; one ignored `net_twitch_live_playback` checks a real live channel.
- `/x/streams/twitch/{login}` (the existing route, dispatched by service) answers our own shape
  with `playlistUrl` and the variant list; `/x/hls/twitch/{login}.m3u8` and
  `/x/hls/twitch/{login}/{quality}.m3u8` rewrite variant and media URLs to `/proxy/twitch/*`,
  refusing any URL that is not https under `ttvnw.net` or `jtvnw.net`; playlists are
  `private, no-store` and the token is fetched per request (never cached).
- `/ui/tw/{login}` renders the poller's live row (LIVE badge, name, title, viewers, since) and
  a `#player-slot` naming `twitch.js`, which plays the proxied master through Shaka with a
  bandwidth-matched quality selector (audio-only variant included); offline channels get a text
  page. The feed "Live now" strip entries now link to it (the subscriptions LIVE row already did).
smoke-fix (as built, 11-25): all 5 known_broken browser smoke checks pass and the wrapper is un-ignored, renamed `net_browser_ui_smoke`. Root causes: (1) `tests/browser/ui_smoke.cjs` was written Puppeteer-style but the runner provides Playwright, whose `page.evaluate(fn, a, b)` passes only the first argument — the `advanceBy` progress poll (`delta > undefined`, always false) and the keyboard polls (Node closure `pauseBefore` referenced inside the page, ReferenceError swallowed by `.catch`) produced fake stalls; fixed to pass one object/arg and return truthy sentinels, and `advanceBy` returns the unrounded value (rounding broke the >1 s threshold). (2) Real bug: `player.js` attached the `rp:pos:` save listeners (`timeupdate`/`pause`/`ended`) only in the native `buildPlayer` fallback; the Shaka path now attaches them too, so resume position saves on the primary path. (3) mini_player console error: Shaka teardown and the boosted-swap re-attach re-run resource selection for the live MSE `<video>`; the single-use MediaSource blob URL fails with `ERR_FILE_NOT_FOUND` while playback keeps advancing (verified real-time, readyState 4). The check window suppresses only that exact message on `blob:` URLs (`mseRelocates` counter, named in the check detail); every other window stays strict. No JS unit-test harness exists for assets (jsdom would be a new dep), so the resume fix is covered by the smoke check itself.

### Moved notes (PROGRESS.md trimming)
- api-keys: migration api_keys (user FK cascade, key_hash unique, prefix, last_used_at throttled 60 s); authenticate() returns AuthSource; per-key governor bucket keyed by sha256 of the key; /x/api-keys GET/POST/DELETE (cap 20, 409, 204/404); /ui/settings create + revoke forms; tests: db, api, web, routes, buckets
- sources-2a: TwitchSource (twitch.rs + twitch/gql.rs): public web GQL `users(logins:)` resolve (login/@handle/URL, 4–25 [a-z0-9_], unknown→NotFound) + live_status batched 100 (type≠live→offline); 429→Throttled; 8 stub-server unit tests + 1 ignored net test
- x-hls: /x/hls/{id}.m3u8 master (H.264 variants, AAC group, maxHeight, no-H.264→404) + {itag} byte-range media playlists via sidx parser; live→307; 10 unit + 10 route + 1 net tests
- sidx layout (authoritative, verified vs real YouTube data): full box = reference_ID u32 (both versions), timescale u32, earliest_presentation_time (v0: u32 / v1: u64), first_offset (v0: u32 / v1: u64), reserved u16 + reference_count u16; 12-byte entries: u32 (bit31 type + 31-bit size), subsegment_duration u32, SAP info u32. Offsets relative to indexEnd+1 (the parser starts the accumulator at first_offset, so it is already folded in), cumulative; media base = index_end+1 only — never add first_offset again.

## Archived from PROGRESS.md (twitch-vod-1a)
- twitch-vod-1a (as built, 11-25): VOD source layer only. `gql.rs`: `GqlRequest.extensions` + optional `query` (persisted requests send no query), VOD token persisted hash (ed230aa…, vars isLive/login/isVod/vodID/playerType/platform → `data.videoPlaybackAccessToken`), plain `VodTower` list query (user.videos ARCHIVE/TIME edges with game+owner.login). `twitch/vod.rs`: `list_vods(login, cursor)` → `VodListPage{items,next_cursor}` — offset cursor `o<n>` over one `videos(first: offset+30+1)` window capped at 100 (the persisted FilterableVideoTower cursor answers IntegrityCheckFailed from non-browser clients, probed); `vod_playback(id)` → meta (`video(id:)`), persisted token, usher `/vod/{id}.m3u8` via `fetch_manifest` (sig/token/allow_source/allow_audio_only/p); expiresAt = publishedAt + 60 days (documented assumption; API exposes no expiry); muted_segments always empty (videoPlayerMutedSegments and Video.mutedSegments both absent for the public web client id, probed). NotFound for null user/video/404 master, Throttled for 429. 12 new unit tests + 1 ignored `net_twitch_vod`.

## Archived from PROGRESS.md (twitch-vod-1b)
- twitch-vod-1b (as built, 11-26): VOD routes + proxy. `api/twitch_vod.rs`: `GET /x/streams/twitch/vod/{id}` JSON (service/id/title/channel/lengthSeconds/createdAt/expiresAt/mutedSegments/hls), `GET /x/hls/twitch/vod/{id}.m3u8` + `/{name}.m3u8?u=` (VOD playlists kept whole — PLAYLIST-TYPE/ENDLIST verbatim; variant `u` re-validated https+cloudfront+.m3u8), `GET /x/channels/twitch/{login}/videos?cursor=`; `twitchVods` capability (base list, no-db ok); reuses twitch_hls `playlist_response/media_uri/rewrite_line/variant_path` (now pub(crate)). `proxy/twitch_vod_media.rs`: `/proxy/twitchvod/{path}?host=…` — qhash over host+path+pairs (same scheme as live; we only sign hosts seen in the upstream master/variant fetched for that client), `*.cloudfront.net` subdomains only, suffixes ts/m3u8/aac/mp4/m4s, https, redirects refused (new `ProxyError::RedirectRefused`, 400). Throttling = retryable 503 like live (`ApiError::throttled` is 503 by design). 13 unit + 9 route tests + 1 ignored `net_twitch_vod_playback`.
- twitch-vod-2 (as built, 11-26): VOD web pages. `web/twitch.rs`: VOD page views + renders (`render_vod`/`render_vod_not_found`/`render_vod_unavailable`, "Past broadcasts" section shared by the live and offline channel pages); `web/pages.rs`: `GET /ui/tw/v/{id}` (calls `state.twitch.vod_playback` — same data as the x route; id grammar digits≤20; NotFound→friendly 404, everything else upstream→friendly 503 retry; live→render, else→offline render, both with the list) and `?cursor=` on `/ui/tw/{login}` (list failure = no section, page intact); thumbnails `{w}x{h}`→480x270 then `api::proxy_images::proxy_image` (now pub). `assets/twitch.js`: VOD mode on `data-twitch-vod` (fetches `/x/streams/twitch/vod/{id}`, plays `hls`, selector from Shaka tracks via the live selector code, resume under `rp:pos:tw:<id>` saved every 5 s / dropped on ended, k+space toggle, arrows ±5 s). app.css: vod-list styles. Unit 12→22 web + 7 server route tests (stub GQL/usher) + 1 ignored `net_twitch_vod_page`; browser smoke green.

## Archived from PROGRESS.md (Done list, memory migration 11-26)
- twitch-live-4 (recorded as "chat relay") and twitch-cron-1 (recorded as "VOD scan"): no matching commit in `git log` and no chat-relay or VOD-scan code in the tree (checked 11-26; crates/relay holds sponsors/RYD/dearrow only, no twitch chat module, no scan job). Recorded as listed in PROGRESS.md's Done list; treat as planned-not-built until the code appears.
- Covered elsewhere (no entry needed): twitch-live-6 live pages + player = `twitch-live` commit + the twitch-live-playback entry above; twitch-live-5 follow UI = sources-2b2a (paste import / unfollow); twitch-vod-1a/1b/2 have entries above.

## test-audit-1 (11-27)
- test-audit-1 (as built, 11-27): ignored-test audit. 384 `#[ignore]` = 334 "requires test database" + 50 `net_`-named network tests (48 with reasons + 2 formerly reasonless, now `#[ignore = "requires network access to Twitch"]` in sources/src/twitch.rs + twitch/vod.rs); inventory, per-group commands and classification in docs/inventory/tests.md. New guard test `crates/server/tests/repo_hygiene.rs::every_ignore_attribute_has_a_reason` (plain-std scan of crates/, fails if any `#[ignore]` lacks a reason; floor assert catches a broken scan). Final runs: db suite 334/334, network suite 50/50 (1 rerun of `net_twitch_vod_playback`), regular suite 950/950 incl. the 9 twitch_follows tests; `net_browser_ui_smoke` flaked once (sponsorblock_loaded) and passed on immediate rerun.

## test-audit-2 (11-27)
- test-audit-2 (as built, 11-27): consistency fixes from the audit. The 9 `twitch_follows` tests got `#[ignore = "requires test database"]` (they had none and failed the regular suite whenever the test DB was down); totals now db 343 / network 50 / regular 941 passed + 393 ignored (final Nov-27 runs: 343/343, 50/50, 941/0, 98 binaries each). Dropped the no-op `--skip known_broken` from the documented suite commands (AGENTS.md, docs/inventory/tests.md). The `sponsorblock_loaded` smoke flake was left untouched after a short look — the check already waits up to 15 s for the `/sponsors/` response and `requestfailed` is diagnostic-only, so no race in the check was found; 4 consecutive smoke passes with no change.

## twitch-chat-1 (11-27)
- twitch-chat-1 (as built, 11-27): anonymous Twitch chat reader, source layer only (no routes/UI/migration). `crates/model/src/chat.rs`: `ChatEvent` (Message/Notice/ClearChat/ClearMsg/RoomState/Connected/Disconnected, externally-tagged camelCase) + `ChatMessage`/`ChatBadge`/`ChatEmote`/`ChatNotice(+Kind)`/`ChatClearance`/`ChatRoomState`; emote ranges are code-point indices. `crates/sources/src/twitch/chat.rs`: `parse_irc_line` (PRIVMSG incl. ACTION \x01, USERNOTICE, CLEARCHAT — msg-id=msg_deleted maps to ClearMsg, target = trailing param — CLEARMSG, ROOMSTATE, PING; tag escapes; never panics) + `connect_chat`/`TwitchChat` over `wss://irc-ws.chat.twitch.tv:443` (`tokio-tungstenite` 0.30, default-features off, connect+native-tls — reuses reqwest's OpenSSL, no second TLS stack; rustls variant rejected: tungstenite wires no CryptoProvider). Anon `PASS SCHMOOPIIE` + `NICK justinfan<5 digits>` (nanos, no rand dep); every line CR-LF terminated (without it Twitch buffers and never answers); frames carry multiple IRC lines (split on \n); PING→Pong (text + WS frames); login validated `^[a-z0-9_]{1,25}$` pre-network; `Connected` on the `001` welcome — Twitch is silent about JOIN for nonexistent logins, so the join ack cannot gate it; pre-welcome NOTICE = rejection → `Disconnected`; bounded mpsc(256) with backpressure, receiver drop stops the reader; connect 15 s / read-idle 120 s timeouts; caller reconnects. 10 unit tests + `crates/sources/tests/net_twitch_chat.rs` (`net_twitch_chat_join` — connect+welcome+parse, never fails on offline channels — and `net_twitch_chat_rejects_bad_login`). Docs: `docs/inventory/twitch-chat.md`.

## twitch-chat-2a (11-27) — chat hub + SSE route
As built: `api::ChatHub` (crates/api/src/chat_hub.rs) keeps one shared
upstream per channel over `sources::connect_chat` behind an injectable
`ChatConnector` trait; caps 50 channels / 200 viewers as constants, 30 s
idle grace, 1→30 s reconnect backoff reset after a stable connection,
RoomState+Connected replay for joiners. `GET /x/chat/twitch/{login}`
(crates/api/src/x_chat.rs) streams `event: chat` + camelCase ChatEvent JSON
with a 15 s `: ping`, `no-store` + `X-Accel-Buffering: no`, inside the
rate-limited `/x/` layers; `chat` added to the base `/config` extensions.
Hub lives in crates/api (needs sources+model and ApiState, unlike the
dependency-free relay crate). Tests: 9 hub unit + 5 route (fake connector).

## twitch-chat-2b — live chat panel on /ui/tw/{login} (read-only)
Chat section (maud `chat_section`) beside/below the player and on the offline
page; new asset `chat.js` mounts one EventSource per twitch page (htmx
boosted-swap aware), renders camelCase ChatEvent JSON with textContent only,
code-point emote slicing through the image proxy (proxy base only when
unsigned), caps at 200 nodes, and persists Hide in localStorage. 4 new Rust
page tests + a `twitch_chat` browser-smoke check fed by canned SSE.
- twitch-chat-3 (Nov 28): chat assets for the live-chat panel — BTTV/FFZ/7TV
  emotes fetched+parsed in sources, cached in api (10 min channel / 1 h global,
  50-channel / 5000-emote caps), served via `GET /x/chat/twitch/{login}/assets`
  with all URLs proxied server-side; chat.js renders badges and third-party
  emotes (exact tokens outside native ranges, zero-width overlays). No no-auth
  public Twitch badge endpoint exists (verified live), so badges ship empty
  with the full rendering path plumbed.
- twitch-vod-chat (Nov 28): VOD chat replay on `/ui/tw/v/{id}`. No-auth GQL
  persisted query `VideoCommentsByOffsetOrCursor` in sources (Twitch's own
  cursors 403 non-browser clients → our `o<seconds>` cursor; pages overlap,
  clients dedupe), new `/x/chat/twitch/vod/{id}` route with a 90 s page cache
  and a `VodChatSource` seam, and a chat.js replay mode synced to the
  `<video>` clock (pending buffer, seek-clear on big jumps, dedupe). Route +
  unit + net_ + browser tests; browser check `twitch_vod_chat`.

## youtube-chat-1 — anonymous YouTube live chat reader (source layer)

Read-only YouTube live chat and chat replay in `crates/sources/src/youtube_chat/`
(innertube continuation polling behind an injectable transport, pure
`parse_actions`, clamped poll loop with id dedupe), emitting the existing
`model::chat` events; one optional model field (`ChatEmote.url`) carries the
allowlisted direct emoji image URLs the Twitch reader never has. Parser,
transport-extraction, fake-transport loop and video-id/classifier tests, plus
`net_youtube_chat_live_join` / `net_youtube_chat_replay` (both self-skipping).
No routes, no hub changes, no UI: that is youtube-chat-2.
- twitch-send-1 (Nov 2026): backend Twitch device-code linking + Helix chat
  sending: sources `twitch/oauth.rs`, `db` `token_crypto` (AES-256-GCM
  envelopes) + `twitch_accounts` table, api `/x/twitch/*` + `/x/chat/twitch/
  {login}/send` behind the `TwitchChatSend` seam, per-user send limiter,
  `chatSend` extension, `[twitch] token_key` config (503 when unset).
- readiness-1 (Nov 2026): report-only first-deploy audit → `docs/READINESS.md`
  (live smoke vs YouTube + Playwright, 54-row Piped route table: 45 compatible /
  2 divergent / 6 not-built-by-decision / 1 missing `/clips`; UI vs Piped
  frontend; ops facts). No product code changed.
- yt-research-1: YouTube per-user sign-in + SABR research (docs only). Anonymous reality check (2026-11-30): IOS client still serves plain signed adaptive URLs (live + normal, range-tested 206), TVHTML5 already bot-checked, `serverAbrStreamingUrl` already in the IOS response; canary far from firing. Protocol study of PipePipeExtractor's sabr package + yt-dlp PO guide; rustypipe auth survey (one client-wide cookie/OAuth slot; OAuth device-code dead per yt-dlp 2025). Plan + sub-step split in docs/research/yt-auth-sabr.md.
- readiness-2: first-deploy fixes from the readiness audit. INSTALL.md first user now `create-user <name> --admin`; listen mode unified to unix socket behind nginx (config.example.toml switched, TCP commented); Backups (pg_dump/pg_restore) + Upgrade/rollback sections. Logging: tiny stderr logger `crates/server/src/logging.rs` (no new deps; levels error|warn|info, `log_level` config key default info, RUST_LOG override), access-log middleware in app.rs (method, path without query string, status, latency ms), warn-level logs for refresher/cache/twitch-loop failures; redaction tests. CLI: `--version` and `check-config` (same load path, no DB/port, secrets never printed; tests). `/search` accepts streams/shorts/films/shows/podcasts (unknown → all, no more 400); `/channels/tabs` accepts both our JSON `data` and upstream's base64 ListLinkHandler/pair forms (tiny base64 decoder in channel_convert.rs). Docs: READINESS.md items marked fixed, api-routes.md mappings, tests.md counts. One route test rewritten by mandate (unknown filter 400 → degrade).
- yt-sabr-1: SABR wire codec as new dep-free crate `crates/sabr` (ump.rs compact-int UMP framing + incremental part reader with pre-allocation size caps; proto.rs hand-written protobuf reader/writer with depth/size caps; messages.rs VideoPlaybackAbrRequest encode + SabrMediaHeader/NextRequestPolicy/StreamProtectionStatus/SabrRedirect/SabrError/FormatInitializationMetadata decode; classify() for UMP parts). Field numbers verified against YouTube's own googlevideo@5.0.1 generated protos, cross-checked against PipePipeExtractor (NOTICE; tables in docs/inventory/sabr-wire.md; only ClientAbrState f74/75 UNVERIFIED). 33 offline unit tests incl. hand-computed request bytes; no network, no routes.
- yt-patch-2: SABR inputs surfaced (vendor patch 8 + model plumbing). rustypipe parses serverAbrStreamingUrl, videoPlaybackUstreamerConfig and per-format lastModified/xtags; Streams/PipedStream carry them as serde(skip) fields (Piped JSON byte-identical, non-leak tests at model, convert and /streams route levels); net test confirms the anonymous Ios client supplies both. live_sabr_canary's "rustypipe exposes no SABR fields" assert replaced by an informational println (obsolete by design, its comment said to revisit).
- yt-sabr-2: SABR session driver in the `sabr` crate (library only, no routes/UI). transport.rs: SabrTransport trait (mockable), HttpSabrTransport (reqwest stream), SabrQuery alr/cpn/rn, hand-written IdleTimeoutStream (30 s per-chunk). session.rs: SabrStartInput (must come from a FRESH uncached player response — serde(skip)), spawned driver task -> bounded mpsc(64) of SabrItem (Segment/FormatInitialization/EndOfStream), watch-based seek (interrupts a live body; always restarts + re-inits), ServerPolicy backoff honoured (cap 30 s), RotateLinkPart URL rotation (max 3 media-less), ProtectionPart ends the session, media_id pairing with header fallback. SabrSessionError at crate root. 23 offline tests (fake transport, virtual time) + net_sabr_session_anonymous, which found and fixed a real bug (live responses use Content-Type application/vnd.yt-ump, not the upstream ustreamer spelling; both now accepted) and answered the step's question: anonymous SABR WORKS without a PO token (docs §6).
- yt-sabr-3a: random-access stream layer on the SABR driver (library only, `crates/sabr/src/stream.rs`). SabrStream wraps one SabrSession: per-format init cache, segment timeline built from media headers as they arrive (no sidx parse — mediaStartTimeMs + per-segment durationMs give ms offsets; segment_index() falls back to fixed duration when no header), LRU byte cap (default 128 MiB) with fetch-then-evict refill (refetch = the session's own seek path, rate-limited by min_seek_distance, interruptible via a seek-epoch guard), per-request timeouts, one segment request per key, dead-stream replacement; SabrStreamTable keyed by video + player params + format id with single-flight open and idle sweep. init_lookup precedence fixed so a terminal session error outranks init bookkeeping. 24 offline tests + net_sabr_stream_random_access (dQw4w9WgXcQ: init, first segments, a 2:30 seek served via a re-estimated seek request, table reuse; SKIPs when SABR inputs are absent). Policy + limits in docs/inventory/sabr-wire.md.

## yt-sabr-3b — SABR HTTP layer (Dec 1 2026)
As built: `SabrServe` (stream table + sid registry + init fallbacks +
60 s sweep) in `ApiState.sabr`; signed segment routes
`GET|HEAD /proxy/sabr/{sid}/{itag}-{lastModified}/init|{seq}` (Range-aware,
404/502/503/504 mapping, access-log masking); static-on-demand MPD
builder (`build_sabr_mpd`, per-segment signed `<SegmentURL>`, durations
from media headers or start-time deltas, tail extrapolation, 1500-segment
cap) behind the SABR branch of `/x/dash/{id}.mpd` and the `/streams`
`dash` field (`[proxy.sabr] prefer`, default off); adaptive-only capped
format selection (3 video + 2 audio); init fallback range-GETs the plain
upstream URL on `InitUnavailable`. Live YouTube delivers no timed,
init-reachable format (see sabr-wire.md "Live observations"):
`net_sabr_http_end_to_end` stays ignored as "known failing until
yt-sabr-3b2"; manifest/routes/table/fallback are unit + fixture + route
tested. Regular 1199/0, db 368/0.

## yt-sabr-3b2 — live SABR timeline + init (as built)
Captured one redacted live session to `crates/sabr/testfiles/` (prep +
active UMP, media parts size-capped) and answered 2a/2b/2c in
docs/inventory/sabr-wire.md: media-header timing comes from the nested
f15 TimeRange ticks; part 42 supplies mime + init/index byte ranges
(f6/f7) + end info (f9/f10); YouTube pushes FIM+init+index only for a
request without `media_start_time_ms` and only for the formats it
selects itself. `segment_index.rs` parses the pushed `sidx`/Cues into a
complete 1..N timeline seeded at init time; media headers anchor onto
those rows by byte offset (`start_byte_range`), sequence spaces
aside. Live runs then measured the forward-playback gap (YouTube goes
silent without an advancing reported position); demand-seek policy in
`segment_lookup`, live proof deferred to yt-sabr-3b2b with
`net_sabr_http_end_to_end` ignored-with-reason.

## yt-sabr-3b2b — forward-playback gap: fallback policy + 3 live runs (as built)
Replaced forward seeks with frontier re-drives (`Control::Drive`:
abandon the silent response, keep position + buffer report, re-post —
what a playing client does), modelled `media_start_time_ms` as presence
(post-init requests carry it explicitly, even 0), rate-limited drives
like seeks, and added offline policy tests. Three live runs: MPD +
both inits + sidx rows serve every time, but zero non-init media parts
arrive for any request shape, so the first media segment 504s; the
trigger for YouTube's media push is still unknown (evidence:
docs/inventory/sabr-wire.md "yt-sabr-3b2b"). `net_sabr_http_end_to_end`
stays ignored with the precise reason.

## yt-sabr-3d (Dec 2 2026)
SABR request aligned to the verified reference client: session identity
now equals the extractor's player client (IOS, via vendor patch #9 +
drift guard), playback requests declare active audio/video in field 2,
carry the full ClientAbrState (viewport/resolution/bandwidth/time/
visibility/rate) and become playback-shaped from rn 1; buffered ranges
cap at the first hole; part-58 protection statuses recorded
(`SabrStream::protection_status_values`). Fixed a real u8 shift overflow
in the WebM vint reader; net_sabr_http now fails (never skips) on plain
player responses after 3 refetches. Still no media push live: status 1
(ok), prep+inits only — evidence and the attestation hypothesis in
docs/inventory/sabr-wire.md "yt-sabr-3d"; Next = PO-token follow-up.

## yt-sabr-4a (Dec 3 2026)
rustypipe-botguard sidecar wired for SABR PO tokens (owner-approved,
explicit `[youtube.botguard] bin` only — `no_botguard()` otherwise), with
`[proxy.sabr] player_client` (mweb|desktop) and identity-following SABR
sessions; content tokens (model `PoToken`, `serde(skip)`, redacted Debug)
into streamerContext f2 + `pot=` init fallbacks; typed errors, warn-once
degrade to the old no-token IOS path, hard call timeout; fixed a real
freshness hole (`streams_fresh` fell back to cached `streams` behind Arc +
RateLimited). Offline-tested against a fake-botguard fixture; live runs are
yt-sabr-4b. Details: docs/inventory/sabr-wire.md "yt-sabr-4a".

yt-sabr-3c (12-03): end-to-end browser validation of the default non-SABR
path: new `net_playback_default_path` + `tests/browser/playback_check.cjs`
(streams / mpd byte-level / MSE append / Shaka playback + muted-retry), all
areas green live; AbortError (READINESS 7) not reproducible (0 console
errors); found WebM `indexRange` is no DASH index (READINESS 8, check fails
by design until the manifest call is made).

yt-dash-webm-1 (12-03): investigated READINESS 8 (WebM indexRange "not a
DASH index"): not reproducible and not ours — proxied rep bytes are valid
EBML init + Matroska Cues; YouTube only remaps some EBML IDs (Segment
18 53 80 67, CueTrack f7, CueClusterPosition f1). playback_check.cjs now
validates WebM reps as WebM (Cues-parsed, clusters fetched) with byte
evidence on failure; STYLE.md final-review rule fixed (stage named files,
never git add -A).

yt-sabr-4b (12-06, cloud session): live botguard runs with the pinned
rustypipe-botguard v0.1.2 — tokens mint; web-family SABR player responses
blocked by the vendored deobfuscator (current player JS unreadable). Fixed:
botguard on no longer breaks plain `/streams` (plain path pinned to
[Ios, Tv], live test `net_botguard_plain_streams_still_work`);
`net_sabr_http_end_to_end` can run with botguard via env vars.

yt-sabr-4c (12-06): player-JS solver = vendored yt-dlp-ejs 0.9.0 in QuickJS
(rquickjs 0.9 → 0.15), SABR-only player mapping + SABR URL `n` transform in
rustypipe (patch 10), WebM Cues parser fixed (0xF1, truncated Segment). Live
MWEB + PO token: first real SABR media; remaining gap is format ramp-up.

yt-sabr-4d (12-06): SABR session follows the player (format pinning, adopt
YouTube's cold-start format, preferred 16/17 narrowed), field 2 = formats
with an init only, SABR contexts 57/59 stored and echoed, drives wait for a
quiet response, stream waiter no longer spins after its first wake-up
(starved the session), transport idle timer registers its waker.
`net_sabr_http_end_to_end` passes live for MWEB and desktop.

yt-patch-1 (12-06): rustypipe patch 11, per-call credentials —
`UserAuthCookie` + `RustyPipeQuery::user_auth_cookie` +
`RustyPipe::user_auth_resolve_cookie`; a query carrying a cookie never uses
the client-wide cookie/OAuth token; nothing cached or stored. Offline
vendor tests inspect the built request headers.

yt-auth-1 (12-06): `model::credentials::Credentials` + new
`Extractor::streams_with_credentials` (default refuses); cache layer
bypasses in both directions, rate layer guards, Arc forwards;
RustyPipeExtractor fetches as the user on [Desktop, Mobile]; login
rejections become `CredentialsRejected` (not a throttle). Not wired into
any route yet.

yt-auth-2 (12-06): migration `youtube_accounts` (owner-approved schema);
`db::youtube_accounts` upsert / status / decrypting read / record test /
delete; envelopes bound to the user id (`token_crypto::encrypt_bound`),
sub-key domain `rustpiped:youtube-cookies:v1`.

yt-auth-3a (12-06): `/x/youtube/cookies` GET/PUT/DELETE + `/test`
(session only; cookies.txt or Cookie header, validated, never echoed; one
signed-in player request per test, once a minute per user; verdicts
recorded); key from the Twitch secret under YouTube labels; extension
`youtubeCookies`.

yt-auth-3b (12-06): `/ui/settings` YouTube account section (approved
warning, status, paste / test / remove forms) on shared api operations;
CSS for the section.

yt-auth-4 (12-06, web UI only): `/x/dash` retries a guest-walled video once
as the signed-in viewer (stored cookies) through their own SABR stream;
`ExtractError::is_login_wall`; signed-in fetches use the SABR web client
(`signed_in_player_client`), resolve the cookie under botguard (cached 1 h)
and attach a content PO token; `owner_for` recognises web session cookies.

sabr-browser-1 (12-06): first headless-browser run of `/ui/watch` with
`prefer_sabr` (MacBook VM, `tests/browser/sabr_watch.cjs`) — fixed the SABR
manifest (Initialization + SegmentTimeline), steered responses counted as
redirect loops, and the end-of-video empty answers failing the session
(the driver now parks); 502 bodies name the failure kind. rustypipe patch
12: one shared evaluated solver per player (rquickjs `parallel`).

clips-1 (12-06): `GET /clips/{id}` → `{"videoId"}` (cached immutable;
404 unknown, 400 malformed) via `Extractor::resolve_clip` (rustypipe patch
13: watch endpoints from `navigation/resolve_url`); web `/clip/<id>` link
redirects to the watch page. Last missing Piped route.

web-playlists-1 (12-06): own playlists in the web UI. api: `playlists/ops.rs`
(pub `user_playlist_{list,create,edit,delete,add_video,remove_video}`,
`public_user_playlist`, `user_owns_playlist`, `PlaylistOpError` with
user-facing messages; same limits and snapshots as the Piped routes; remove
checks the video id at the position so a stale page cannot remove another).
web: `user_playlists.rs` — GET/POST `/ui/playlists`, POST `/ui/playlists/add`
(htmx → the form fragment with the outcome; plain → 303 to the video),
POST `/ui/playlist/<uuid>/{edit,delete,remove}` (delete needs `confirm=1`);
`/ui/playlist/<id>` renders a hyphenated-UUID id from the database (owner
gets the forms); "Playlists" nav link; `form_checks_with` + `FormPolicy`
(sign-in return page per form). Tests: `user_playlists_tests.rs` (8),
`web_user_playlist_routes.rs` (5 DB); the shared stub answers `WATCHABLE_VIDEO`.

youtube-chat-2 (12-06): YouTube live chat in the web UI. api: `ChatHub`
takes a key rule (Twitch login / video id); `ChatHub::youtube()` shares one
anonymous `sources::YoutubeChatClient` poller per live video;
`GET /x/chat/youtube/{videoId}` (same SSE frames as Twitch; emoji URLs
rewritten to proxy URLs, dropped unless on ggpht/ytimg); `youtube-chat`
extension; `ApiState.youtube_chat_hub`. sources: standard emoji keep
their glyph (only custom emoji are emotes). web: `twitch::chat_panel`
shared; live watch pages get the panel; chat.js uses `emote.url`.
Live-verified (`net_youtube_chat_route_relays_a_live_chat`). Replay of
finished streams not built (needs time offsets in the model).

twitch-send-2 (12-06): Twitch chat sending in the web UI. api:
`twitch_chat_ops.rs` (pub `twitch_link_start/poll`, `twitch_linked_account`,
`twitch_unlink_account`, `twitch_send_chat`, `twitch_chat_send_enabled`,
`TwitchOpError` with viewer-facing text); `POST /x/twitch/link/start` now
calls `twitch_link_start`. web: `twitch_link.rs` — settings section
(`#twitch`: link → code + Twitch activation link (only twitch.tv/id.twitch.tv
URIs are linked) → "I entered the code" check → linked; unlink),
`POST /ui/settings/twitch/{link,check,unlink}`, send box in the chat panel
for linked viewers (htmx swap, plain 303 fallback) via
`POST /ui/tw/{login}/chat`; unlinked viewers get a settings link.
`chat_panel` takes the send box. Not verified against real Twitch
(needs an owner account, like the YouTube sign-in check).

transcript-1 (12-06): transcripts. api `transcript.rs`: `video_transcript`
(extractor streams → `choose_track` → caption baseUrl with `fmt=json3`,
https://www.youtube.com only, 15 s / 4 MiB caps → `parse_json3`, one line
per event, whitespace collapsed), `GET /x/transcript/{videoId}?lang=`,
`transcript` extension. web `transcript.rs`: closed "Transcript" section on
captioned non-live watch pages, loaded in place through htmx
(`/ui/transcript?v=&lang=`, also a plain page), language links, lines with
`data-seek`; player.js seeks in place on `a[data-seek]` clicks for the
playing video (capture phase, before htmx boost); chapter links get it too.
Browser check `transcript_seek`; live test `net_transcript_reads_a_real_caption_track`.

audio-download-1 (12-06): audio download. api `audio_download.rs`:
`GET /x/download/{videoId}/audio?itag=` — `choose_audio` (itag, else the
original track's best `audio/mp4`, else best), upstream googlevideo URL
read in 10 MiB `range=` pieces (60 s each) as a streamed body that ends
short on any failure, `Content-Disposition` with ASCII + UTF-8 names
(`file_stem` from the title), `Range: bytes=N-[M]` → 206, 416 otherwise,
4 concurrent downloads (static semaphore, 503 beyond), `audio-download`
extension. web: "Download audio" link (`hx-boost=false`, `download`) in
the watch actions row for recorded videos; `.watch-actions` is a flex row.
Live tests: resumed range (ftyp at offset 4) and a whole file byte-exact.

sub-groups-1 (12-06): subscription groups in the web UI. api `group_ops.rs`
(pub `user_groups`, `user_group`, `create_user_group` (100-group cap),
`rename_user_group`, `delete_user_group`, `set_user_group_channels` —
only the user's YouTube subscriptions, diffed into adds/removes;
`GroupOpError`; title rule shared with ltsync `valid_title`),
`parse_form_values` for checkbox lists. web `sub_groups.rs`:
`/ui/subscriptions/groups` (list + create), `/ui/subscriptions/groups/<id>`
(rename, channel checklist, confirmed delete), linked from the
subscriptions page; feed `?sgroup=<id>` (carried in `FeedFilters` through
toolbar, last-visit and load-more links; ignored when not the user's
group; a group's feed does not mark the feed seen) + group chooser.

browser-signed-in-1 (12-07): a signed-in browser check that needs no
YouTube traffic: the app served in-process with the test database and the
stub extractor, driven through sign-in, "Save to playlist" (htmx swap),
the playlist pages and a subscription group (`net_browser_signed_in_flows`).

twitch-adfree-1 (12-07): optional ad-free Twitch viewing. db: migration
`twitch_sessions` (user_id PK, token_blob, login, updated_at; envelope
bound to the user; own key domains). sources: `gql_as` (OAuth header; 401/403
→ Unavailable `SESSION_REJECTED`), `playback_as`, `session_login`
(`currentUser { login }`); the twitch test stub records request heads.
api `twitch_sessions.rs`: `TwitchSessions` (key from `[twitch] token_key`,
else `hash_secret`), `normalize_twitch_token` (bare, `OAuth …`, or a
cookie line with `auth-token=`; 20–64 alnum), `store_twitch_session`
(checked with Twitch first), `twitch_session_status`, `remove_twitch_session`;
`/x/hls/twitch/{login}.m3u8` requests playback with the signed-in viewer's
own token and falls back to anonymous when Twitch refuses it (no-store,
nothing shared). web: settings "Twitch ad-free viewing" section (draft
warning, password field, saved login/date, remove); the settings page is
assembled once (`api_keys::settings_sections` + `SectionNotices`).

rich-text-1 (12-07): descriptions and comments render properly, with
clickable timestamps and links. Bug found on the way: both are the
extractor's HTML (rustypipe `to_html`: `<br>`, `<a href>`, `<b>`), which the
watch page escaped, so users saw literal tags. web `rich_text.rs` reads that
small HTML token by token and rebuilds it with maud (text, `<br>`, links
only; everything escaped again): YouTube links → this site's YouTube-style
paths (`/watch?v=…&t=…`, `/@handle`, `/playlist?list=…`), a timestamp of
the page's own video also gets `data-seek` (in-place seek), other http(s)
links open in a new tab with `noopener noreferrer nofollow`, other schemes
become text; bare `m:ss`/`h:mm:ss` in text become seek links (within the
duration). `youtube_urls::parse_time_spec` is shared. The comment test's
"escaped tags" assertion now asserts the fixed behaviour (tags dropped,
never rendered). Live check `net_watch_description_renders_breaks_and_links`.

youtube-chat-3 (12-07): YouTube chat replay on finished streams. model:
`Streams.was_live` (serde skip; from the player's `isLiveContent`).
sources: `parse_replay_actions` (each event with its envelope's
`videoOffsetTimeMsec`), `replay_seek_token`; `YoutubeChatClient::
replay_start` bootstraps through the innertube `next` answer (the `/watch`
page is bot-checked from cloud addresses): a renderer with `isReplay`
gives its `reloadContinuationData` token, and the first replay page gives
the `playerSeekContinuationData` token that `replay_page(Offset)` uses with
`playerOffsetMs`; `replay_page(Cursor)` continues. Pages are windows that
may start before the offset. api `youtube_replay.rs`:
`GET /x/chat/youtube/replay/{id}?offset|cursor` in the Twitch VOD chat
shape (messages only, emoji proxied, starts cached 20 min/256 videos).
web: `twitch::chat_replay_panel` shared; finished streams get a "Chat
replay" panel on the watch page, read by chat.js's existing replay mode.
Live tests: `net_youtube_chat_replay_pages_seek_and_continue`,
`net_youtube_chat_replay_route_pages`.

player-extras-1 (12-07): sleep timer and audio-only mode on the watch page.
New island `player-extras.js` (+ hashed static route) mounted on a
server-rendered `[data-player-extras]` row under the player (hidden until
the script mounts): the sleep timer pauses after 15–90 minutes and says
when; "Audio only" (remembered as `rp:audioOnly`) hides the picture
(`.player-slot.audio-only`) and caps Shaka at 144p through the new
`rpPlayer.currentShaka()`. Browser check `player_extras`.

translated-subs probe (12-07, not shipped): a `/x/subtitles/{id}/{lang}.vtt`
route fetching the caption baseUrl with `fmt=vtt&tlang=<lang>` got 429
"Sorry" pages from the cloud and from the MacBook's home address (both vtt
and json3), while the same URL without `tlang` returned WebVTT. Reverted;
noted in PLAN.

player-extras-2 (12-07): storyboard preview while seeking — player-extras.js
listens for `rp:player-ready`, picks the widest `previewFrames` set up to
200 px with safe (proxied) sheet URLs, and on `seeking` shows the target
frame (CSSOM background position, no inline style markup) with its time
over the picture, hidden 0.7 s after `seeked`. Bug fixed on the way:
ui.js moved the playing video to the mini-player (or tore it down) on
every htmx swap, so in-page fragments (Show transcript, Save to playlist,
comment replies) pulled the video out of the page; it now acts on boosted
(navigation) swaps only, like chat.js and twitch.js. Browser checks:
`player_extras` covers the storyboard; `transcript_seek` asserts the video
stays in `#player-slot`.

player-extras-3 (12-07): loudness normalisation. model `Streams.loudness_db`
(serde skip; extractor `main_loudness`: the default/original track's first
`loudness_db`). The watch page's extras row carries `data-loudness-db` and
a "Normalize volume" toggle on loud videos (> 0.1 dB; quiet ones are not
boosted, like YouTube). player-extras.js routes the Shaka (same-origin
MSE) video through a Web Audio gain of 10^(-dB/20), built only after a
user gesture so a suspended context never silences autoplay; remembered
as `rp:normalize`. Browser check `player_extras` covers on/off gain and
continued playback (0.99 dB → 0.892 on the smoke video).

admin-metrics-1 (12-07): instance overview for admins. db
`instance_counts` (one query: accounts, live sessions, YouTube
subscriptions, Twitch follows, tracked channels, feed items, playlists and
their videos, history, API keys, `pg_database_size`), `user_by_id`. api
`admin.rs`: `mark_started` (called when the app is built), `admin_overview`
(+ RSS from /proc/self/status, chat hub channel counts, SABR sessions,
pending Twitch links), `user_is_admin`, `GET /x/admin/overview` (bearer,
key or cookie session of an admin, else 404). web `/ui/admin` (visitors →
sign-in, non-admins 404) and an admin-only link in Settings.

live-signin-1 (12-08): automated sign-in checks on the helper.
`server/tests/live_signin.rs` reads throwaway secrets from
`RUSTPIPED_SIGNIN_DIR` (`youtube-cookies.txt`, `twitch-auth-token.txt`),
skips without them, and prints only `SIGNIN {check, ok, detail}` lines. On
the helper a run script keeps the secrets in an owner-only folder, runs
the cross-built binary and saves the lines only after checking no secret
value appears in the output. First run with a real account: the session
resolves and the cookies unlock age-restricted videos, but only through
WEB; MWEB (the old signed-in client) kept "Sign in to confirm your age".
`signed_in_player_client()` now always returns Desktop (no parameter; the
SABR identity follows it). Signed-in answers carry a session PO token
minted for the account's full datasync ID (rustypipe patch 11 gains
`UserAuthCookie::datasync_id`; `BotguardClient::session_po_token`).
SABR results (report-only lines): ordinary video, anonymous and signed in,
protection status 1; age-restricted signed in, status 2 with either token
binding, and the answer has no direct URLs — recorded as a known gap.

age-message-1 (12-08): clear message for age-restricted videos (owner's
decision after the reference run; see PLAN.md Known gaps). extractor
`ExtractError::is_age_restricted` (age phrases, a subset of the login-wall
phrases). api `AGE_RESTRICTED_MESSAGE`: `From<ExtractError> for ApiError`
answers it for age refusals (Piped `/streams`, `/x/dash`). Watch page: age
refusal → 403 "Age-restricted video" + "Watch on YouTube" link; another
lasting refusal (private, removed) → 404 "Video unavailable" with
YouTube's reason (it said "temporarily unavailable, try again" before);
guest walls like the bot check keep the 502 "temporarily unavailable".

watch-signed-in-1 (12-08): the yt-auth-4 signed-in retry was unreachable
from the web UI — the watch page fetched the video anonymously and a
guest wall ended in the error page before the player could reach
`/x/dash`. `watch_streams` now retries a bot-check wall once as the viewer
with stored cookies (`api::viewer_credentials`, now public); age walls go
straight to the age page (no retry; YouTube refuses those streams). Stub:
`BOT_WALLED_VIDEO`; test `the_watch_page_retries_a_bot_wall_signed_in`.

live-badge-1 (12-08): LIVE badges on YouTube cards, and a cache fix.
`StreamItem.is_live` (from rustypipe's `VideoItem.is_live`) drives
`stream_card` (search, channel, related videos). Internal display fields
(`Streams.was_live`, `Streams.loudness_db`, `StreamItem.is_live`) were
`serde(skip)`, so the persistent metadata cache (JSON rows) dropped them:
after a restart or an in-memory eviction the chat replay panel and the
volume toggle vanished. `model::in_cache_form` (thread-local switch used by
the persistent writer) now writes them while every API response skips
them, so the Piped JSON is unchanged; signed SABR values and PO tokens stay
`serde(skip)` in both forms.

## PLAN.md sections moved here (12-08, all done)

## Now (in order; owner-approved 11-20, see docs/DECISIONS.md "jellyfin-rs backend extensions")
1. **sources-2b** — `/x/feed` (discovery-time order, opaque cursor),
   `/x/streams/{service}/{id}`, `/x/subscriptions` done (2b1); Twitch follows done
   (2b2a: paste import, unfollow, service-correct feed matching); Twitch live poller +
   `/x/live` + live items in `/x/feed` + web live strip done (2b2b).
2. **api-keys** — per-user keys (`Authorization: Key …`), per-key rate-limit bucket.
   Done (11-23: hashed keys in `api_keys`, `Authorization: Key` accepted wherever
   tokens are, session-only for key management/logout/account delete, `/x/api-keys*`
   + `/ui/settings` section, per-key inbound bucket, `apiKeys` extension).
3. **Twitch VODs** (`expiresAt`, muted segments), then chat. (Live playback done:
   `TwitchSource::playback` + `/x/streams/twitch/{login}` + `/ui/tw/{login}`. Source
   layer done (twitch-vod-1a): `TwitchSource::list_vods` (plain `videos` connection +
   offset cursor — the persisted tower query's cursor is integrity-challenged off-
   browser) and `vod_playback` (persisted VOD token → usher `/vod/{id}.m3u8`; expiry =
   publish + 60 days; muted segments not exposed to the public web client id).
   Routes done (twitch-vod-1b): `/x/streams/twitch/vod/{id}`,
   `/x/hls/twitch/vod/{id}.m3u8` + variant playlists via `/proxy/twitchvod/`
   (qhash-signed, `*.cloudfront.net`, media-suffix allow-list, no redirects),
   `/x/channels/twitch/{login}/videos`, `twitchVods` capability.
   Web pages done (twitch-vod-2): `/ui/tw/v/{id}` VOD page (metadata +
   "expected to be available until" + muted note + Shaka VOD island with
   resume under `rp:pos:tw:<id>` and k/space/arrow keys), "Past broadcasts"
   with a plain `?cursor=` link under `/ui/tw/{login}`. Chat hub + SSE route
   done (twitch-chat-2a): `api::ChatHub` (one shared upstream per channel,
   caps, backoff, idle grace; fake connector in tests) +
   `GET /x/chat/twitch/{login}` SSE + `chat` capability. Read-only chat panel
   done (twitch-chat-2b): `chat_section` on the live + offline twitch pages +
   `chat.js` island (EventSource, textContent-only rendering, code-point
   emotes via proxy, 200-node cap). Badges + BTTV/FFZ/7TV done (3). Chat
   sending backend done (twitch-send-1): device-code linking + Helix send
   behind the `TwitchChatSend` seam, encrypted `twitch_accounts` rows,
   `/x/twitch/*` + `/x/chat/twitch/{login}/send`, `chatSend` extension,
   `[twitch] token_key`.) Web UI done (twitch-send-2, 12-06): settings
   "Twitch chat" section (device-code link, check, unlink) + send box
   under the Twitch chat panel. VOD chat replay panel done (twitch-vod-chat).
4. **cleanup (part 3)** — done (cleanup-3): `subscriptions.rs` → `subscriptions/{types,resolve,handlers,html}.rs`,
   `sources/src/twitch.rs` → parent + `twitch/{usher,status}.rs` + `twitch/tests.rs` (inline tests moved out);
   `player.js` mini split already shipped in 5f-1 (`player-mini.js`), `player.js`/`chat.js` are single stateful
   IIFEs — not splittable as pure moves.
   (Parts 1–2 done: absolute RSS/Atom links, deleted playlist 404, `/c` cache header,
   session sweep + cap; no `#[allow]`, `mod.rs` → named modules, splits.)

## Phase 7 — Twitch and the rest (owner order, 11-17)
1. **Sources design** (with the owner, before code): a source layer for items
   (video | live | vod), live status, channel uploads and chat, shared by YouTube and Twitch.
   Scaffolding built (`crates/sources`: `Source` trait + `YouTubeSource`, shared types in
   `model::source`); nothing calls it yet.
2. **Twitch**: playback (GQL token → HLS, proxied), live status in the combined feed (live
   pinned first), VODs, clips, low latency, theater mode. (2a done: `TwitchSource` in
   `crates/sources` — public web GQL `users` query: `resolve_channel` + batched `live_status`
   (100/batch); live `playback` done (twitch-live-playback: GQL token → HLS, proxied);
   `channel_items` and VOD playback still Unavailable.)
3. **Chat** (YouTube live chat in the web UI done: youtube-chat-2; YouTube
   chat replay done: youtube-chat-3, 12-07): one relay for Twitch chat (read; send via device-code login; emotes, badges,
   notices, BTTV/FFZ/7TV) and read-only YouTube live chat / chat replay.
4. **Optional ad-free Twitch** via a pasted, encrypted per-user session token.
   Built (twitch-adfree-1, 12-07; warning wording is a draft for the owner;
   not yet tried with a real Twitch account).
5. **Audio download** and **transcripts** — done (12-06): transcript-1
   (`/x/transcript/{id}` + watch-page section with in-place seeking) and
   audio-download-1 (`/x/download/{id}/audio` + "Download audio" link).

age reference run (12-08, recorded from PLAN.md): headless Chromium on the
helper with the same account behaves like rustpiped — status 2 with about
10 MB of media (the grace allowance), then status 3 — even after upgrading
from a 10-byte cold-start token to a full 97-byte BotGuard token; ordinary
videos get status 1. Making an automated browser look non-automated was
ruled out (bot-detection evasion). Not pursued: minting the token in the
viewer's own browser; using the grace allowance.

prefs-1 (12-09): stored web UI preferences (owner decisions 12-09: per
account; quality, autoplay next, subtitles, theme, codec, feed defaults,
collapse defaults, buffer size; set in Settings and sticky from the
player). Migration `user_preferences` (one jsonb object per user,
cascade). `api::UiPrefs` validates every key of a partial update
(all-or-nothing) and reads stored rows leniently; `GET`/`PATCH
/x/preferences`. Web: "Preferences" section first on `/ui/settings`
(`POST /ui/settings/preferences`, full form, unchecked = off) and
`POST /ui/prefs` (player-only keys: quality, subtitles, autoplayNext; 204).
Nothing applies the preferences yet (prefs-2..4).

prefs-2 (12-09): pages apply the preferences. `WebSession` carries
`user_id` + `prefs` (one more small query per signed-in page);
`SessionView.theme` puts `data-theme` on `<html>` and the matching
`color-scheme` meta for a fixed theme (app.css: light vars for
`[data-theme=light]`, and the system light block skips `[data-theme=dark]`).
Watch page: `watch_body_with(.., prefs)` wraps description, comments and
related in a closed `<details class="watch-collapsed">` when chosen (no
empty block without a description); default markup unchanged. Feed: a bare
`/ui/feed` 303s to the preferred view; `FeedFilters.pin_view` makes links
to the plain view say `group=newest` (only for users with non-default feed
prefs, so everyone else's URLs are unchanged).

prefs-3 (12-09): the player applies the preferences. The watch page puts the
signed-in user's player keys in `data-prefs` (+ `data-prefs-csrf`); guests
keep theirs in localStorage `rp:uiPrefs`. player.js: quality cap (native
default index; Shaka picks the largest offered height at or below it, ABR
off), Shaka `streaming.bufferingGoal` and `preferredVideo` codec (`av01`,
`vp09`, `avc1`; the browser check saw VP9 play), and a pick in the quality
or subtitles picker saves the new default (`POST /ui/prefs` or
localStorage). New Shaka subtitles picker (Shaka exposes no per-language
tracks to the native menu): lists the video's tracks, fetches one only
when shown (preferred language on load, manual before auto), marks a
failing one unavailable; subtitles render in Shaka's overlay
(`setVideoContainer` before attach; the native display needs a `data:`
track the CSP blocks). Bugs found on the way, all pre-existing:
subtitles never loaded through the proxy for any client (`/proxy/api/timedtext`
fell into the image catch-all, which refuses YouTube's host: new
`captions_proxy` route, exactly www.youtube.com/youtube.com); caption URLs
labelled `text/vtt` never asked for it (`webvtt_url` adds `fmt=vtt` on
`/api/timedtext`); `safeMediaUrl` dropped this instance's own absolute http
URLs and accepted protocol-relative `//host` paths (now same-origin or
https only). Browser check `player_prefs` (14 checks).

prefs-4 (12-09): autoplay next. `watch_next::next_watch_url`: the next video
of the page's `list` (a local playlist by uuid via `public_user_playlist`,
else a YouTube playlist through the cached extractor), else the first
related video; a same-origin `/ui/watch` URL in the extras row's
`data-next-url`, with an "Autoplay" switch (the `autoplayNext` preference
via `rpPlayer.saveUiPref`). player-extras.js: on `ended` (capture phase)
a 5 s countdown over the picture with Cancel, then a boosted link; playing
again cancels. `WatchExtras` bundles the optional watch-body inputs.
Browser check `autoplay_next` (15 checks); route test for the local
playlist case.

layout-1 (12-09, from the screenshot review): the player's pickers and
SponsorBlock's "Player settings" moved out of the 16:9 frame into
`#player-controls`, a row the watch page renders under the video
(player.js/player-sb.js fall back to the shell without it; cleared on
restart and teardown), so the video fills its frame. Upload dates read
"Aug 28, 2026" (`format_upload_date`; other text kept). Settings form:
labels beside fields, checkboxes before their text, short fields; the
extras row's select styled. Screenshots search "crelly mold" and watch its
first result.

prefetch-1 (12-09, after the timing benchmark: cold watch 1.6 s, warm
40 ms): hover prefetch. `GET /ui/prefetch?v=` warms the metadata cache
with the video's streams and, if those answered, its first comments page,
then answers 204 (400 for a bad id; never an error body). ui.js: a watch
link under a resting pointer (120 ms) or with keyboard focus triggers it
once per video, at most 8 per page (reset per boosted page), never in
data-saver mode. The cache already coalesces concurrent fetches of a key,
so a click during a prefetch waits for the same upstream request. Browser
check `hover_prefetch` (16 checks).

lib-1 (12-11): `ExtractError::Unavailable` keeps rustypipe's reason as
`UnavailableKind` (text markers stay the fallback). `CachedExtractor`
reports each upstream streams answer to an optional `PlayabilityRecorder`;
`api::ItemFlagsRecorder` writes `item_flags` in the background. `/x/feed`
reads the flags with one query; `ApiError` gains `reason`, and
`with_reason_status` gives `/x/hls` and `/x/streams/youtube` 403/404/503
(`/x/dash`, web player only, keeps its statuses like `/streams`). Tests: `x_error_reasons.rs`, feed flags route test, item_flags
DB test, cache recorder unit tests.

lib-2 (12-11): vendored rustypipe reads the members-only badge
(`BADGE_STYLE_TYPE_MEMBERS_ONLY` on `videoRenderer`, `badgeViewModel.badgeStyle
== BADGE_MEMBERS_ONLY` on lockup metadata rows; shapes from NewPipeExtractor and
yt-dlp) into `VideoItem.is_members_only`; `StreamItem.access` (`ItemAccess`, cache form
only). The feed refresher calls `mark_members_only_if_unknown`. `[feed]
check_new_items` / `check_rate_per_hour` start `flag_check_loop` (per minute,
48 h window, 24 h retry pause). `itemFlags` extension; `api::VideoId` re-export.

lib-3 (12-11): `channel_meta` table (`ChannelMetaRow`, upsert keeps fields a
fetch lacks, `stale_channel_meta` over subscribed channels). YouTube:
`refresh_channel` stores `api::channel_meta_of(channel)`;
`backfill_channel_meta` (10 per maintenance round, boxed). Twitch:
`ChannelMetaSource` trait, `USERS_META_QUERY` (description, bannerImageURL,
profileImageURL), `refresh_meta_once` every 30 poll rounds. `/x/subscriptions`
reads it; `proxy_any_image` routes jtvnw.net via `/proxy/twitch/`.
`channelMeta` extension. `net_twitch_channel_meta` passes from the cloud.

lib-4 (12-11): `LiveStatus` / `TwitchLiveStatus` gain name, avatar_url,
game (`status_of` reads displayName, profileImageURL, stream.game);
`twitch_live` columns display_name, avatar_url, game; the stream-start
feed payload carries uploaderName/Avatar/Url, login, game.
`api::twitch_art` builds signed live previews at three sizes;
`x_feed::twitch_artwork` fills Twitch items (payload, then `channel_meta`);
`/x/live` adds thumbnail(s), avatar, game, itemId. The exact-body `/x/live`
test now removes and checks the five new keys before comparing.

lib-5 (12-11): `USERS_QUERY` reads `stream.archiveVideo { id }` into
`LiveStatus.vod_id`; `twitch_live.archive_vod_id`; `twitch_apply_round`
merges `vodId` into the broadcast item while live and `ended: true` when the
channel goes offline or restarts. `TwitchSource::vod_info` /
`VodInfoSource`; `resolve_vods_once` (20 per round, 30 tries) merges
`vodThumbnail`, `duration`, `expiresAt` or `vodGone`. `/x/feed` kinds via
`twitch_kind`; `twitch_art::vod_thumbnails`; rendering moved to
`render_items`, shared with the new `GET /x/feed/items`. `twitchArtwork`
extension. Net tests: `net_twitch_vod_info`.

lib-6 (12-11): vendor patch 7 restored (`map_lockup` assigns the computed
`is_live`/`is_upcoming`). `Extractor::channel_tab_fresh` (cache layer and
Arc forward). `youtube_live` table (`replace_youtube_live` keeps first-seen
starts, `youtube_live_by_video`, `youtube_live_for_user`,
`youtube_live_watch_list`). `feed_refresh::check_youtube_live` (Live tab:
live rows + dated feed rows), called from `refresh_channel` when RSS shows
an id the Videos tab lacks; `youtube_live_round` every 3 ticks. `/x/feed`
YouTube `live` kind and `live` flag; `/x/live` merges YouTube entries.
`youtubeLive` extension; `api::ContentItem` re-export; `extractor::
encode_tab_data` export.

lib-answers (12-11): `history::get_watch_entry` (`GET /x/history/{videoId}`,
404 when absent). `twitch_vod_list` adds `thumbnails` (`twitch_art::
vod_thumbnails`) and `expiresAt`; the web channel page fills both template
forms and uses `proxy_any_image`. `docs/openapi.json` (OpenAPI 3.1, 18
paths) served by `api::openapi`; `server/tests/openapi_routes.rs`.

web-live-1 (12-11): `web::feed::mark_youtube_live` (feed page and load-more)
sets `is_live` for items in `youtube_live`; `live_strip` takes YouTube rows
(link `/watch?v=`, "N watching"). `api::YoutubeLiveRow` re-export.

live-poll-1 (12-11): `x_live::live_items` + `live_version` (hash of sorted
service:id:itemId); a static `watch` channel (`notify_live_changed`) wakes
waiting requests, which subscribe before the first read. Raised by the
Twitch poll after commit and by `check_youtube_live`. `liveLongPoll`
extension; test `x_live_long_poll_waits_for_a_change`.

history-ids (12-12): `HistoryItem` gains `service` and `id`; OpenAPI
`HistoryItem` requires them.

subs-avatars (12-14): `list_user_subscriptions` falls back to
`channel_meta` avatars (Twitch rows had none). The web UI still loads
images straight from the CDNs (CSP `img-src https:`); only video, captions
and a few Twitch images go through the proxy.
web-images-1 (12-14): web pages wrap every image in `card::image_src`
(`api::web_images::proxied_image`, settings from a task-local set by a
router middleware); CSP `img-src 'self' data:`. `proxy::image_cache`:
popular-image cache used by `/proxy/` images and whole-object
`/proxy/twitch/` requests (`x-rustpiped-cache: hit`), `[proxy] image_cache_mb`.
audit-1 (12-14): security audit; `qhash` compared in constant time at all
three checks; `auth_sweep_routes.rs` sweeps the account routes with no,
bogus and other-user credentials.
clippy-1100 (12-19): clippy 1.100.1 `result_large_err`:
`x_youtube_cookies::caller` returns `ApiError` instead of `Response`;
`sub_groups::page_user` returns `Box<Response>`. No behaviour change.
secret-required-1 (12-19): `ServerConfig::load` calls the new
`require_hash_secret` (missing or blank `[proxy] hash_secret` = config error,
exit 2); example configs carry a placeholder; binary-spawning tests write a
secret. INSTALL.md: required secret + nginx `$uri` log format for `authToken`.
Twitch emotes: `proxy::upstream_url` exempts `static-cdn.jtvnw.net`
`/emoticons/v2/{id}/default/dark/1.0` (plain id, no other pairs) from the
qhash check; `pages.rs` always passes the chat proxy base.
Expectation updated to the owner decision (equally strict): `cli_tests`
`check_config(None)` now must fail and name `hash_secret` (it asserted the
secret-less defaults were valid).
sabr-ladder-1 (12-19): `api::sabr_index_seed` range-GETs init + index per
format (URL from the plain answer, same itag and lastModified) and
`SabrStream::seed_init_and_index` fills the timeline; manifest in ~3 s with
the whole ladder, one AdaptationSet per mime, nominal bandwidth; requested
formats round-robin over heights. `StreamReadiness`: the manifest waits for
a real answer and falls back on a refused session. Driver: controls apply
once (a seek was re-applied on every request; a backoff wake dropped
one), drive targets (`min(segment start, frontier)`, applied at request
build), parked wakes and the response-header wait are steerable; network
errors re-post up to 3 times instead of ending the session. The manifest's
SABR open runs in a spawned task (a fresh install's first open took ~15 s,
past the player's 10 s manifest timeout, and each retry cancelled it). SABR identity from
`Extractor::sabr_player_client` (IOS when botguard is off).

rebrand-1 (12-19): the project is Renard. Binary, CLI, logs, unit
(`deploy/renard.service`), example paths and docs renamed; `RUSTPIPED_*` test
variables are `RENARD_*`. The key-derivation and CSRF labels keep the old name
(stored secrets). The web UI takes the Foxden family's Ember theme (warm
near-black, cream text, fox-orange/amber gradient with dark text, Inter 15px,
8/10px radii) plus a warm light variant; the header carries the new mark, a fox
head in profile shaped like a play button (`crates/web/assets/renard-mark.svg`),
also the favicon as a `data:` URI. INSTALL.md says how to move an install.

ux-1 (12-20): first fixes from a headless-browser UX review. `/ui/history` is a
page (cards with where you stopped, remove, clear behind a box, pause/resume,
"Older" paging; nav link). Vendored rustypipe: metadata parts with sibling keys
were dropped, so channel pages showed the video count as subscribers (patch 15);
collaboration videos ("A and B") failed with "could not find secondary_info"
(patch 16). The no-accounts page explains itself, `/ui/<anything>` is "Page not
found", a failed watch offers Try again / Open on YouTube, "1 video", a space
after "yet.", and a fallback name for commenters YouTube sends without one.

ux-2 (12-20): Twitch. `/ui/tw/{login}` asks Twitch directly (one GQL user
lookup, `web/src/twitch_public.rs`) when the channel is not in the signed-in
user's live table, so any live channel gets the player, also without an
account. Live playback was broken for every channel: Twitch now requires
`streamPlaybackAccessToken(params: {platform, playerBackend, playerType})`;
`net_twitch_live_playback` had skipped it as "nobody live" and now fails on
any error other than offline/throttled. Past broadcasts are cards with
relative dates; offline, they come before the chat; "Open on Twitch".

ux-3 (12-20): Search pages carry Videos/Channels/Playlists/All pills (plain
links, `search::filter_tabs`). YouTube and local playlists get "Play all"
(first video with `list`). `web/src/playlist_queue.rs` loads the `list`
once per watch page; it feeds both the queue panel (`.watch-side` column,
above "Up next") and autoplay (`watch_next::next_watch_url` is now sync over
the queue, no second playlist fetch). Playlist byline separator.

ux-4 (12-20): Channel pages get section pills (Videos, Shorts, Live,
Playlists; only those the channel has) via `?tab=`, rendered from the
extractor's `channel_tab` (`web/src/channel_tabs.rs`); load-more carries the
tab data. Two YouTube format changes fixed in vendor rustypipe: channel
uploads lacked views/dates (patch 17), the Shorts tab was empty (patch 18).
The subscribe button already existed (absent only without accounts).

ux-5 (12-20): "Show replies" is a quiet text link. Narrow screens: the
header search wraps to a full-width row (rule last in app.css so it beats
the base `.site-search`), the nav scrolls; on the one-column watch page
`.watch-main` is `display: contents` so the side column (queue, Up next)
orders before the comments. Coarse pointers get 40px tap targets. Settings:
`api_keys::settings_page_body` puts preferences before API keys; subtitles
are a language `<select>` (a saved tag outside the list stays). Twitch
import: label above the box, button "Add to my follows".

ux-6 (12-20): player-sb.js keeps the API category keys internal and shows
`SB_INFO` names and notes (settings rows with a colour swatch, bar tooltips,
"Skipped Sponsor" toasts); modes read Skip/Ask/Off; a `.player-sb-legend`
after `#player-controls` lists the categories this video has (off ones are
no longer drawn) and the chapter tick. "Wide player" (player-extras.js,
`rp:wide`) adds `.watch-wide` to the grid: the one-column order of narrow
screens, player capped at the window height; the button hides at ≤900px.

install-1 (12-20): INSTALL.md is a numbered Debian/Ubuntu walk (rustup,
psql user/db, a five-key config checked with `check-config`, socket +
`usermod -aG renard www-data`, certbot standalone with stop/start hooks,
`read -rs` for create-user passwords). Fixed claims: admins cannot manage
users (only the overview); secrets need 32+ characters. Container: two-stage
Debian image (uid 10001), Compose with postgres:17, port on host loopback,
`trust_forwarded_for = true` since nginx is not a loopback peer there.

install-2 (12-21): INSTALL.md gains Arch variants: pacman packages (Arch's
`rust`), a one-time `initdb` + enabling postgresql, nginx user `http`, the
sites-enabled include for Arch's nginx.conf, a certbot renew timer (Arch
ships none), /var/cache/nginx created explicitly; container packages per
distro (Debian 12's docker-compose is v1, so Podman there).

fix-1 (12-21): owner's test install. Seeking died with 403: YouTube now
serves IOS-client stream URLs only for about the first minute without a GVS
PO token (byte boundary ~72 s; TV/Android clients refused, web clients give
no URLs), and SABR ends on protection status 2 (anonymous, even with
botguard; continuing on 2 led to status 3 after a seek). Not fixed: needs PO
token work. Fixed: plain MPD put every dubbed language in one audio set, so
Shaka picked a dub by bitrate; now one set per track, original first with
Role main, dubs Role dub (SABR requests only original audio). Botguard:
startup and check-config request a real test token (MemoryDenyWriteExecute
crashes V8 while --version passes); INSTALL and the unit say to override
that rule. /x/dash logs a WARN line naming why SABR fell back.

fix-2 (12-21): seeking fixed. Plain stream URLs now come from a new
VISIONOS client first (vendor patch 19; clientName 101, as in googlevideo's
Shaka example and YouTube.js): its URLs serve the whole file without a PO
token, where IOS URLs 403 past ~1 minute. The botguard-less SABR path keeps
IOS (its session identity). SABR tokens go into streamerContext.poToken as
decoded bytes (`sabr::po_token_bytes`; before: the base64 text's bytes).
Web-client SABR still ends on protection status 2 for some videos; googlevideo
re-mints and continues on 2/3, not done here (the fallback is plain links).
Also: VISIONOS falls back to IOS/TV in a second call (rustypipe does not
move on after a mapping error); audio formats without contentLength no
longer fail the player (vendor patch 20); formats without byte ranges
(-1) stay out of the MPD, and the player plays such a video (a former live
broadcast) from its HLS playlist; the manifest proxy's rewritten URLs keep
the /proxy mount and carry a qhash (YouTube HLS was 404/400 before).

web-1/web-2 (12-22): web-client SABR keeps playing. Why it was refused:
YouTube trusts a visitor's PO tokens only after that visitor's watch page
ran BotGuard in a real browser and posted the answer to /api/stats/atr;
rustypipe's visitor data never did, and a jsdom/Node BotGuard answer is
detected. web-2: opt-in `[youtube.attestor]` (crates/extractor/src/
attestor.rs): Chromium driven over DevTools (tokio-tungstenite) opens one
watch page every 15 min, keeps the page's VISITOR_DATA only once the page's
own SABR playback reached protection status 1, and the SABR player request
uses it (not after 25 min; trust measured >16, <41 min). Headful on its own
Xvfb: 6 of 6 trusted (~8 s); headless: ~1 in 3 anonymous, 0 of 6 signed
in; headless also needs --disable-blink-features=AutomationControlled and a
DevTools UA override. The bot-check page (playabilityStatus LOGIN_REQUIRED)
is recognised and backs off an hour: ~15 test runs in an hour got the test
IP blocked. web-1: SABR sessions re-mint a PO token after status 2/3 and
continue (sabr::PoTokenSource, give up after maxRetries refusals).

web-3 (12-22): SABR manifests that would play worse than the plain links
(no audio yet, no video, or only video below 360p where the plain links
have 360p+) fall back to plain links with a warn line
(sabr_manifest::incomplete_reason): seen on the owner's server, Big Buck
Bunny got 144p and no audio over SABR. The attestor moved off Big Buck
Bunny to "Me at the zoo" (suspected: the attest video's own SABR session
was the one capped; not confirmed). Attestor under systemd: the shipped
unit's rules plus @pkey, ptrace, chroot syscalls (found by audit log),
MemoryDenyWriteExecute=false, TasksMax, PrivatePIDs=no
(deploy/renard-attestor.conf); Chromium gets HOME inside its profile
(ProtectHome broke its crash handler) and a graceful exit (orphans 6 -> 4
per run; crashpad and zygote detach on purpose, so process 1 must reap).

web-4 (12-22): owner's report, jnKVe2eIlGo stalled at ~66 s and the
player reset. Cause: the attestor's runs had timed out since 03:21 (the
19 s attest video was buffered whole in the first request, so the page
never got a trusted/refused answer), its last visitor was past 25 min,
and SABR went ahead untrusted. Fixes: attest video back to Big Buck Bunny
(the BBB 144p/no-audio case recurred with "Me at the zoo" as the attest
video, so that theory was wrong; the web-3 fallback covers it), run
timeout 90 s; `Extractor::sabr_untrusted` (attestor configured, no fresh
visitor) keeps the DASH route on plain links; `/x/dash/{id}.mpd?plain=1`;
the Shaka player reloads once from `?plain=1` at the same position when a
stream errors after it played (verified on the live site with the new
JS: caught at the stall, reloaded at 69.2 s); the SABR table replaces a
session that ended instead of handing it to the next viewer.

access-1 (12-22): `[accounts] login_required` (default off): the login gate
(crates/api/src/login_gate.rs), installed as a layer in server::app only
when on. Passes the web session cookie, a login token (Authorization
header or `authToken` query) or an API key; open: /healthcheck, /config,
/login, /register, /ui/login, /ui/static/*, /proxy/* (qhash-signed). Pages
303 to /ui/login?next=..., the rest 401 JSON. Config validation refuses it
without a database. The owner's LibreTube fork will send the token on
every request (stock LibreTube does not).

audio-1 (12-22): dNmBqgEfwLI (20 auto-dubs) played the Bangla dub over
SABR: the session's audio was lmt 1797961787474302 (`acont=dubbed-auto:
lang=bn`) although only the original's formats were requested; requests
left ClientAbrState.audio_track_id (field 69) empty, so YouTube chose.
Fixes: SabrStartInput.audio_track_id = the original track's id when dubs
exist; the SABR manifest matches formats by itag+lastModified (labels were
the first same-itag dub's) and falls back to plain links when a session
still delivered a dub; the Shaka player shows an audio-language picker
(Shaka 5 getAudioTracks/selectAudioTrack; original first, marked).
Verified on the live site with the new JS: 21 languages, English
(original) selected, switching to German plays de-DE.

audit-1 (12-22): fixes from a six-part code audit.
- Twitch chat: badges and emotes reach the image route (its host list
  lacked static-cdn.jtvnw.net and the BTTV/FFZ/7TV CDNs: every one 400'd);
  IRC PING gets the text `PONG :tmi.twitch.tv` (was a WebSocket pong).
- Web: chat.js and player-extras.js load through ui.js from
  `data-island-src` markers (htmx strips <script> on boosted swaps, so they
  only ran on full loads); player.js drops /streams answers and retry
  timers from an earlier page (generation counter).
- Limits: an `Authorization: Key` gets its own inbound bucket only after a
  lookup found the key valid; SABR counts every opening stream per owner,
  re-checks the owner cap at insert, and frees the gate on a late reject.
- Twitch variant playlists: `u` is signed (qhash over the URL, bound to
  the login or vod id); unsigned VOD `u` let anyone relay any
  *.cloudfront.net content.
- Proxy: qhash is 32 hex chars (was 8; same recipe, the old value is its
  prefix); every /proxy response carries nosniff and a sandbox CSP.
- Subscriptions: an override import deletes only the channels it drops
  (delete-all cascaded into the groups and lost names/avatars).
- Botguard: the stderr tail is cut on a character boundary (could panic).

ops-1 (12-23): from the install agent's playback report.
- Probe from the dev box (12-23): VISIONOS links play in full (0/5/50/95%
  and byte 0 again, audio and video, 8jPQjjsBbIc and DOG2lmRNMdA); IOS
  links 403 past about a minute, with or without botguard; TV fails
  everywhere ("The page needs to be reloaded"); MWEB and desktop give no
  plain URLs (SABR only). So a PO token cannot rescue plain links.
- The VISIONOS -> IOS/TV fallback logs one WARN with the reason.
- A bot check met by the extractor pauses the attestor for an hour (one
  WARN); refused attestor runs back off 5, 10, 20, 40, 60 minutes.
- A bot check gets reason "bot_check" (was "unavailable"); the /x/ media
  routes answer it with 503, /streams and /x/dash keep their historic 500.
- The full network run once saw BBB's plain link 403 at 3/4 (a rerun
  passed): likely a VISIONOS blip falling back to IOS, as on the VPS.
- New live test: the same links at 0/50/90% and from the start again.

sabr-web-2 (12-24): a real signed-in browser studied on the owner's desktop
(KDE, same VPS address as the install; the owner signed in a throwaway
account; captures under .agent-tmp/re, never committed).
- The browser plays fully over SABR on that address: desktop WEB
  2.20261222.00.00, player calls with SAPISIDHASH and a per-call PO token;
  SABR requests carry no cookie and no Authorization, one session-bound PO
  token reused for the whole session; protection status 1 throughout.
- Renard's signed-in path (WEB 2.20241216.05.00, botguard token bound to
  the datasync ID) is trusted the same way with a fresh cookie.
- The browser renews __Secure-1PSIDTS/3PSIDTS (and the SIDCC set) through
  accounts.youtube.com/RotateCookies every 10 minutes while a YouTube page
  is open (the first call right after sign-in got 429). A cookie copy 17
  minutes old was refused ("did not accept the account credentials") while
  a copy read a minute later worked: a pasted cookie cannot last.
- Wait tickets: a first response can be a NEXT_REQUEST_POLICY backoff
  (4–24 s seen) plus SABR_CONTEXT_UPDATE type 5 (a timestamp and the same
  duration), no media; the next request echoes the context and media
  follows. The browser got them too (3 of ~7 sessions); its first request
  with the 10-byte placeholder token got 24 s. Renard got one on every
  first request (4–24 s); neither the browser's token, URL and config,
  nor its client state, client info, `rn` from 1 or `cver` in the URL
  avoided it.
- Fix: the session publishes the announced wait's end; a waiting segment
  request and the manifest wait stretch past it (the manifest's 8 s budget
  dropped such sessions to plain links). The web player's manifest
  request allows 45 s (Shaka's default gives up after 10 s).

sabr-web-1 (12-24): the session keeper.
- Probe first (owner's desktop, Xvfb, empty profile): a browser context
  seeded over DevTools with only the youtube.com cookies of a live session
  was signed in at once (`LOGGED_IN` true) and its page called
  RotateCookies (200) within a second, then every 10 minutes. After 16
  minutes the first copy read from it was refused and the current one
  played with protection status 1 throughout.
- `extractor::SessionKeeper`: one long-lived Chromium (the attestor's
  launch code, now `attestor::Browser`), a browser context per Renard
  user seeded from a `Cookie` header (secure, `.youtube.com`, `__Host-`
  by URL), one YouTube page each, anti-throttling flags; a dead browser
  is restarted and every session seeded from its last cookies.
- `api::spawn_session_keep`: hands every stored cookie over at startup and
  each newly saved one (removing drops it); every 3 minutes writes changed
  cookies back (`Db::refresh_youtube_cookie`, keeps the save time and test
  result); a jar without SAPISID/__Secure-3PSID records "expired".
- Measured: about 360 MB (PSS) for the browser with one session.
- Live test `net_signin_keeper_renews_a_saved_session` (RENARD_SIGNIN_DIR):
  seeded from a header, renewed within 20 s, signed-in request with the
  renewed cookies works; it writes them back to the file.
- Downtime: a written-back cookie left unused for 19 minutes was seeded
  into a new keeper, renewed and signed in. A cookie dies when another
  copy of the session renews it, not with age, so restarts keep sessions.

sabr-web-4 (12-24): kept sessions watch every video signed in.
- `/x/dash` reads the viewer's cookie live from the keeper
  (`kept_viewer_credentials`; the database copy trails by up to 3 min) and
  opens SABR with `SabrServe::open_stream_kept`: the signed-in player
  response first; refused, the guest fetch, or nothing when the attestor
  has no trusted visitor (the manifest then serves plain links at once).
  Kept viewers need neither `prefer_sabr` nor the attestor; `?plain=1`
  recovery is unchanged. Without the keeper nothing changes.
- Live test `net_signin_kept_session_plays_every_video_signed_in`: with
  `prefer_sabr` off and no attestor a kept viewer got a SABR manifest for
  dQw4w9WgXcQ (716 segment URLs), segments loaded, and the write-back
  stored a renewed cookie within the 3-minute interval.

sabr-web-3 (12-24): WEB requests in the browser's layout.
- Reference: a signed-in Chromium's 88 SABR requests over 20 videos,
  redacted to `crates/sabr/tests/fixtures/browser_layout.txt` (field
  numbers, constants, capability blobs; no token, cookie or URL). The
  test `browser_layout_tests` compares a WEB session against it.
- `SabrClientIdentity::from_innertube` gives the WEB client the browser's
  client info (`en_US`, `X11` from its user agent) and the browser state
  (`crate::browser_state`): every field the browser sends, zeros written
  out, no playback rate, timers since start/seek, the per-video
  capability block (state 38, per codec the tallest format, from all
  adaptive formats) and display block (72). Length prefixes are padded
  the way the browser's encoder pads them (3 bytes for request and
  context messages, 2 for xtags). URL: `cpn, cver, rn, alr`, `rn` from 1.
- The client version is the live one rustypipe uses for its player
  request (read from its cache file, `extractor::client_versions`), not
  the year-old fallback.
- Live: a signed-in WEB session streamed 30 audio + 30 video segments
  (with a seek), protection status 1 on all 26 answers; the kept-session
  end-to-end test passed.

rustypipe-fork (12-27, owner-approved): rustypipe comes from our own fork.
- `Cargo.toml` names <https://github.com/lordkitsuna/rustypipe> at a fixed
  commit; `vendor/` (rustypipe and the yt-dlp-ejs solver) and
  `[patch.crates-io]` are gone. No crate was added; `ress`, `fancy-regex` and
  what only they needed left `Cargo.lock`.
- What behaves differently is listed in the fork's `RENARD-CHANGES.md`. The
  most important: history dates no longer panic from 1 to 3 January 2027,
  each login has its own visitor ID, signed-in requests are gzipped and send
  consistency tokens like the browser's, and `get_watch` names the home page
  as `referer`.
- YouTube Music lists now state an artist's monthly audience, which arrives
  as the subscriber count.
- Checked live with the throwaway account: 3 of 3 age-walled videos unlock
  through `get_watch`. In the same test no SABR segment arrived in time
  (protection status 1 throughout, guests and signed in); the vendored copy
  gives the same result on that machine, so the switch is not the cause.

x-streams-viewer (12-29, owner: "Yes" to the /x/streams change): `/x/streams/youtube/{id}` fetches as the viewer.
- After key-viewer the install agent's log still showed Foxden's
  `/x/streams/youtube/{id}` and `/x/hls` 503 with the guest bot check:
  both fetched as a guest whoever asked.
- `x_streams` takes the viewer's fetch (`viewer_streams`, like `/streams`):
  a session or API key gets the user's kept session and signed-in retry;
  that answer is `private, no-store` (Vary: Cookie, Authorization) and its
  membersOnly/ageRestricted are null (it says nothing about guests).
- `with_sabr_dash` (streams.rs) uses the `/x/dash` rule
  (`has_plain_dash_links`): a signed-in answer's only link is the muxed
  itag 18, so its `dash` field now points at `/x/dash` (in `/streams` and
  `/x/streams` alike), which plays with the same key.
- `/x/hls` stays guest-only: it is built from plain links, which a
  signed-in answer lacks. A linked service plays `/x/dash` with its key
  on every request.

key-viewer (12-28, owner: "yes the API key is meant to be a per user secret so it should be treated as being that user"): an API key plays as its user.
- Foxden (linked with a user's key, `Authorization: Key rpk_…`) got the
  guest bot check on every video: `sabr_proxy::viewer_id` took only a
  session token or the web cookie, so a key was a guest for YouTube.
- `viewer_id` now takes any credential `authenticate` accepts. With it a
  key gets the user's kept session and signed-in retry, owns the SABR
  streams it opens (`owner_for`), sends watch reports and plays Twitch
  with the linked Twitch account (ad-free); the routes that
  manage cookies, keys and sessions still refuse keys.

web-resume (12-27, owner: a video watched in the app started over on the desktop, and the app then did too): the web player resumes where any device stopped.
- The watch page resumed only from the browser's own `rp:pos:<id>`, never
  from the stored history, then posted its position to `/ui/history`
  (latest wins), so the app's position was overwritten with the desktop's
  new one. Confirmed from the code; the app's side reads and writes the
  server as it should.
- `watch.rs`: signed in (a playlist that remembers, too), the slot carries
  `data-resume`, the stored position by the app's rules (`resume_at`: the
  first 5 s and the last 10 s start over). `player.js` puts it in place
  of the browser's `rp:pos:<id>` when the page loads, so every load in
  the page (a rebuild, the native fallback) starts there until playback
  saves a newer position; `?t=` still wins.
- Browser smoke: `watch_reports_sent` signed in also removes the video
  from the history first (it needs a start at 0).

fix-plain-404 (12-27, live log of 7de7b10 from the install agent): the app's recovery after a restart gets SABR, not a 404.
- After the deploy restart the Android app's SABR stream was gone; it
  asked `/x/dash/{id}.mpd?plain=1` (the player's recovery) and got 404
  "No DASH streams" four times, then SABR without `plain`. A signed-in
  web answer has a link only on the muxed itag 18, so the video did not
  count as SABR-only and `plain` took the plain path, which builds from
  separate formats only. Inferred from the code and the log (no warning
  line, 0.6 s answers); the query string is not logged.
- `has_plain_dash_links` (dash_manifest.rs): a plain manifest needs a
  separate video or audio format with a link. A video whose answer has
  SABR inputs and only a muxed link counts as SABR-only (one without SABR
  inputs keeps the plain 404); a failed SABR open falls back to plain only
  when a plain manifest can be built.

fork-correctness (12-27, owner: "Yes" to the offline work on the fork's next version): rustypipe 15d9eb9.
- Pin edcf9d7 -> 15d9eb9: the fork's correctness audit (its RENARD-CHANGES.md
  "The correctness audit of 2026-12-27"; 74ba93b) plus fields the owner
  asked for (`explicit` on music tracks and albums, `video_count` on
  channel items; Renard does not show them yet).
- Behaviour Renard may see: an answer whose streams cannot be read is an
  error; a refused visitor data request is `HttpStatus` (a 429 reaches
  the rate breaker, `throttle.rs`); a redirected API request is
  `HttpStatus(3xx)`; `player_from_clients` asks the next client when the
  player code is unusable; audio track language and type are filled for
  SABR formats too (`convert/xtags.rs` now repeats that, harmlessly).
- No code change here: the error mapping already covers the new kinds.

signed-in-smoke (12-27, owner: "Lets do that moving them to signed in versions. The anon route will be bot blocked frequently"): the browser smoke runs signed in.
- `net_browser_ui_smoke_signed_in` (`crates/server/tests/browser_smoke_signed_in.rs`,
  ignored: test database, runner, botguard, `RENARD_SIGNIN_DIR`): the app
  in-process with the real extractor; a registered user holds the test
  YouTube login; `ui_smoke.cjs --signed-in` logs in before the first
  check. Its pages' watch reports are answered locally.
- `ui_smoke.cjs`: `signed_in` check; `player_prefs` saves the account's
  preferences on the settings page (and puts the old ones back);
  `watch_reports_sent` has no guest half signed in and still marks the
  page (without a kept session the server serves a signed-in viewer as a
  guest while the guest fetch works); `transcript_seek` shows the panel
  text when it has no lines.
- First runs: 24/24 signed in, including `watch_reports_sent` (play,
  tick, seek with its start, pause) and the checks the guest bot wall had
  failed. The plain-link and default-path tests stay guest-only: a
  signed-in fetch is the desktop web player, SABR without plain links.
- `net_signin_collaboration_video_names_its_uploader` (`live_signin.rs`):
  the collaboration uploader check through the signed-in fetch.

fork-audit (12-27, owner: deploy the tested state first, then the audited fork): rustypipe edcf9d7 and two host checks.
- Pin raised from c4b8391 to edcf9d7: the fork's security audit (its
  RENARD-CHANGES.md "The security audit of 2026-12-27"): https-only stream
  and manifest URLs, the session PO token only for YouTube hosts, bounded
  framesets and botguard runs, player code refetched after 1 hour.
- SABR requests go only to https googlevideo.com hosts, also after a
  redirect part or an HTTP redirect (`sabr::is_googlevideo_url`, checked
  in `HttpSabrTransport`; a refused host is retried and then ends the
  session like an unreachable one, nothing is sent to it). The HLS sidx
  fetch checks the stream's host
  against the proxy's allowed domains before fetching (only its
  redirects were checked).

sabr-hold (12-27, owner via the fork session: "Yes, add a message so that it's clear what's happening"): the player says why a video waits.
- The wait YouTube announces before a SABR stream's first media is the
  ad break the page would show (fork session, captures and live; see
  sabr-wire.md "Wait tickets"). rustypipe c4b8391 adds
  `VideoPlayer.has_ad_slots`; `Streams.ad_break` and the SABR stream
  carry it. The slow-start log line names it.
- `GET /x/sabr-hold/{videoId}`: the wait left on the viewer's own open
  stream and whether it is an ad break (no YouTube request, never
  cached). The web player asks while the manifest is pending and shows
  "YouTube is holding this video for an ad break: N s" (neutral without
  an ad slot) until the wait ends or the video plays.
- Nothing tells YouTube an ad was shown. Preparing the video early is
  left for later (owner: "We can skip prepping the video early").

sabr-start (12-27, owner: "lets keep debugging ... coordinate"): where a slow start goes.
- Measured with the fork session on two networks: desktop WEB SABR
  sessions (every signed-in video) are announced a ~4 s wait before the
  first media; MWEB and the real browser (capture 12-27) get none. A
  fresh server's first video waited 14 s for its manifest (debug build).
- Fixes: the manifest's drive asked for segment 0, which never exists
  (segments count from 1), so each drive ran its 2 s out; it now asks for
  the first listed segment. live_signin's SABR checks asked the same and
  always failed. A manifest slower than 2 s logs where the time went.
- Open: why desktop gets the wait (12-24 ruled out the request content;
  the HTTP/TLS stack and the client are left).

yt-get-watch (12-27, owner: "lets go with both ... #1 up now"): signed-in fetches ask like the page.
- Why: the throwaway account plays in real Chrome on the server's address
  while Renard's signed-in player calls are refused. A capture of that
  Chrome (2026-12-27) showed its watch page never calls
  `/youtubei/v1/player`: the first video comes in the watch HTML, every
  click is one `/youtubei/v1/get_watch` (player and watch-next requests
  together). The 12-24 `player` calls were home-page hover previews.
- rustypipe patch 23: `get_watch` with the browser's body layout; the
  answer's two parts map through the existing mappers. Renard's
  `streams_with_credentials` uses it in place of `player_from_client` +
  `video_details` (one request instead of two).
- Not copied: the gzipped body, the link's `params`, the page's context
  extras (`configInfo`, `deviceExperimentId`, `rolloutToken`,
  `clickTracking`, `adSignalsInfo`), the page's `att/log`.

yt-watch-reports (12-27, owner: "lets work on sending that data"): a signed-in viewer's watching is reported to YouTube.
- Why: from 01:52 UTC YouTube refused every signed-in player call of the
  owner's throwaway account while the owner's own account played fine in
  Firefox on the same address. A Firefox capture (sanitized) showed the
  page reporting playback all along; Renard had streamed hours as the
  account without a single report.
- rustypipe patch 22: the player response's two report URLs
  (`playbackTracking`), with a fresh playback nonce, and
  `send_playback_report` (a browser-profile GET with the login cookie,
  youtube.com only, errors without the URL).
- `api::watch_reports`: per (user, video) state from each signed-in fetch
  (`note_signed_in`); the page's schedule (10, 20, 30, 54 s, then every
  40 s, pause and resume at once, comma ranges after a seek, `final=1` at
  the end). `POST /x/watch-report` takes the player's events (Origin
  checked for cookie sessions) and sends the due reports in the
  background as the viewer's account. The SABR session uses the reports'
  nonce. `Extractor::send_watch_report` (passed through the rate layer).
- Web: a page fetched signed in carries `data-watch-reports`; player.js
  then posts play, pause, seek, a 5 s tick and the end (keepalive on
  leaving).
- Unconfirmed until deployed: whether YouTube counts these GETs (the
  page POSTs with its XSRF token). Check: the account's YouTube history.

fix-config-and-loops (12-27, behaviour audit, last group): settings and loops do what they say.
- fix-limits-zero: a zero `[limits]` rate or burst passed validation and
  then panicked at start; it is refused unless the limits are off. A zero
  `[feed] check_rate_per_hour` is refused while the check runs.
- fix-check-rate: below 60 checks an hour the background check still made
  one a minute (60 an hour); its rounds are spread out now.
- fix-live-order: the live check's channel list was cut at 50 in
  channel-id order, which could drop channels that were live; live
  channels come first, then the item dated nearest now. Feed rows carry
  no upcoming mark, so a fresh upload still counts as a candidate.
- fix-image-cors: an image served from the cache had no CORS headers, so
  browser clients failed on cached images.
- fix-opensearch-limit: `/opensearch/suggestions` had only the general
  inbound limit; it takes the search limit like `/suggestions`.

fix-account-pause (12-27, owner report): a refused account is not asked again and again.
- From 01:52 UTC YouTube answered every signed-in player request of the
  owner's account with "Video unavailable" (public videos, the cookie
  test too), while the keeper renewed the cookies normally. Renard kept
  asking: each try ran the kept fetch, the guest fetch and then the same
  account again with its stored cookies, and the player retried every
  failure (13 signed-in requests in about a minute).
- fix-account-pause: two different videos refused that way within 10 min
  pause the account's signed-in requests for 10 min (logged once); the
  credential lookups answer nothing meanwhile, so every path serves the
  viewer as a guest. A signed-in success clears the count.
- fix-kept-once: after a failed kept fetch, `/streams` and `/x/dash` make
  no second signed-in request; the kept session's lasting refusal is the
  answer instead of the guest's bot check.
- player.js: no automatic retry of a 404 or a lasting refusal (private,
  removed, geo-blocked, members-only, age-restricted); Retry stays.
- fix-error-pages (ui.js): a boosted click whose page answered an error
  showed nothing, and tore down the playing video; the HTML error page is
  swapped in now, and the player is left alone when nothing is swapped.

fix-web-ui (12-26, behaviour audit): web forms and links do what they show.
- fix-twitch-unsub: the subscriptions page's unsubscribe button for a
  Twitch follow always answered 400: the handler checked its numeric
  Twitch user id against the YouTube `UC…` grammar. A `service=twitch`
  form now takes a Twitch user id (1-20 digits) and only unsubscribes.
- fix-shaka-prefs: volume, mute and speed were saved only by the native
  player; the Shaka player (nearly every video) restored them but never
  saved a change.
- fix-channel-links: description links to `youtube.com/channel/…`,
  `/c/…` and `/user/…` kept their path, which here is a Piped JSON route,
  so they opened raw JSON. A channel id goes to `/ui/channel/{id}`; a
  legacy name (no web page for it) opens on YouTube in a new tab.

fix-playback (12-26, behaviour audit): SABR sessions, seeds and walled manifests do what they say.
- fix-sabr-ended: `SabrServe::reused` handed out a session that had ended
  until the idle sweep, and every retry kept it alive, so the video fell
  back to plain links (or a SABR-only one answered "retry shortly") for
  minutes. An ended session is no longer reused.
- fix-table-race: `get_or_open` left a gate in place when it returned an
  existing stream, and two callers replacing the same ended stream could
  both open one. The gate is released on every path, and replacing an
  ended stream shares one gate.
- fix-seed-timeout: the index-seed fetches shared one timeout, so one slow
  format dropped every seed. Each fetch has its own timeout now.
- fix-wall-plain: after a guest wall, `/x/dash` threw the signed-in answer
  away when SABR was not usable for it, and the viewer got the guest
  refusal. It now builds the plain manifest from the signed-in links, as
  the kept-session path does.
- fix-sabr-only: YouTube's SABR-only answers keep their formats with an
  empty URL (rustypipe patch 10), but the SABR-only checks looked for empty
  lists. `Streams::has_plain_links` (a format with a URL) decides it now in
  `/streams`, `/x/dash`, the SABR completeness check and the watch page's
  "Download audio" link (shown only with a plain audio link).

fix-pause-resume (12-26, owner report): a long pause no longer kills the player or its place.
- A paused SABR session is dropped after 120 s idle; on resume its segments
  answered 404. The player tried the plain links once, and when that
  failed it destroyed itself, leaving a dead player. The destroyed element
  then read 0 s, and the pagehide save of 0 s erased the stored position,
  so a reload started over.
- `player.js`: a stream that dies after it played is reloaded at the same
  position and play state, first from the same source (the server opens a
  fresh session, with fresh links), then from the plain links. Every
  death gets the full ladder, up to three a minute. When all steps fail,
  the player shows "Could not load the video." with a Retry that rebuilds
  it at that position, which is also saved for a page reload.
  `savePosition` never writes from an element with no media loaded.
- Browser smoke `stream_recovery`: a few refused segment requests recover
  at the position, still playing; refusing every request ends in Retry
  with the position kept, and Retry resumes there.

fix-guest-cutoff (12-26, behaviour audit; owner chose guest-only): bot checks slow guests.
- The rate layer's breaker never opened on YouTube's bot check: `is_throttle`
  looked for rustypipe's error, but `map_error` had already turned it into
  `ExtractError::Unavailable` (its test built the never-seen shape by hand).
  Guests kept hitting YouTube through the check, and stale copies were not
  served.
- New `UnavailableKind::Refused` keeps rustypipe's IP-ban, captcha and
  try-again reasons. A guest refusal (or YouTube's bot-check text) opens a
  guest-only cutoff with its own backoff; signed-in fetches pass it, and a
  refusal on a signed-in fetch opens nothing. 429, botguard failures and
  login requirements still stop everything. `ExtractError::is_guest_refusal`
  (a guest wall or the cutoff) decides the signed-in retry in `/streams`,
  `/x/dash` and the SABR open, so a viewer with cookies keeps playing.
- fix-stream-age: a cached streams answer whose links are dead (their own
  `expire=`, 10 min margin) is fetched again: a database row could be up to
  the fresh TTL old and then live a full TTL in memory, and the error
  fallback served rows up to a week old. A hit no longer re-inserts into the
  stale cache (which restarted its TTL on every hit).
- fix-resolve-errors: `/@handle`, `/c/`, `/user/` and clip lookups mapped
  every failure (429, network, bot check) to not-found; only "nothing
  there" is not-found now.

fix-login-limit (12-26, behaviour audit): every password check is limited.
- The LibreTube routes `/v1/account/login` and `/v1/account/register`
  checked passwords and created accounts with no attempt limit (only the
  general inbound limit). Login now goes through the shared `check_login`
  (10 failures per name, 100 per address, per 15 minutes); register counts
  against the same 20-per-address limit as `/register`.
- The limit held only for guesses sent one after another: each failure was
  recorded after the password hash, so a burst sent at once all passed the
  check (30 parallel guesses: 30 tries, now 10). `LoginLimiter::attempt`
  checks and counts in one step; a right password gives the address its
  count back (`forgive`) and clears the name's.
- Unresolved clients' register attempts no longer share the login bucket
  (`reg:unknown`), so failed logins cannot block registering and back.
- With `[accounts] login_required`, the gate let no LibreTube client sign
  in: `/meta` and the /v1 login and register routes are public now.
- fix-ryd-abort: the Return YouTube Dislike fetch that /streams starts
  alongside the extractor is aborted when it is not needed (the comment
  said dropping the handle cancelled it; a dropped tokio handle detaches).
  INSTALL.md now says RYD sees every played video id while enabled.
- Doc: `trust_forwarded_for` trusts every TCP peer, public ones included.

fix-dub-track (12-26): SABR plays the original audio, not a dub.
- Reported by the install agent from the owner's server: b1_yS1SeTvs
  (English original, 20 dubbed tracks) played a non-English track, with
  audio only on or off. One session's Opus track was the Tamil auto-dub.
- Cause: the WEB/MWEB player answers (the ones SABR plays, guest and
  signed in) send each format's `xtags` as base64url protobuf, and
  rustypipe reads the track type only from the plain text form. Every
  track was untyped, and the original-audio choice counted untyped tracks
  as original, so all dubs went into the session.
- `extractor::convert` decodes the protobuf `xtags` (`acont`, `lang`) when
  rustypipe gave no type or language. A probe of the video afterwards
  typed all 132 guest and 92 signed-in tracks; the originals are all
  `en-US.4` (docs/inventory/sabr-wire.md "Audio track tags").

fix-old-cookie (12-26): an old `/ui` session cookie moves to the whole site.
- The owner saved fresh YouTube cookies and a video still played as a
  guest: the install agent found the keeper holding the session, but
  `/x/dash` and `/streams` arrived without a viewer. That browser had
  signed in before fix-kept-web, so it held only the `Path=/ui` cookie,
  which the player's own requests never carry; only a new sign-in
  replaced it.
- Every signed-in HTML page under `/ui` now re-issues the cookie at
  `Path=/` (the session's remaining lifetime) and expires the `/ui`
  copy; a request with two session cookies gets the old one expired.
  Static assets and handlers that set their own cookie are left alone,
  and an unknown or expired token is not re-issued.

log-signed-in-1 (12-25): signed-in failures are logged; signed-in SABR
opens make no guest seed fetch.
- The owner's phone showed "Sign in to confirm you're not a bot" while
  Settings said the cookies were good: viewer_streams dropped the
  signed-in error and returned the guest one, so nothing said why.
- Every signed-in fetch that fails now logs a `WARN streams:` line with
  the video, the path (kept session / retry after a guest wall, for the
  page, the manifest or SABR), the outcome (rejected, bot_check,
  throttled, failed) and YouTube's reason. A guest wall the viewer had
  no cookies for is logged too.
- The answers are unchanged: the viewer still sees the guest refusal
  (the owner chose logging only, not a reason in the app).
- skip-seed-1 (owner 12-25): while this server's guest requests meet the
  bot check (the attestor's hour-long pause, new `Extractor::
  guest_flagged`), a SABR session opened as the viewer no longer fetches
  the guest player answer for index-seed URLs: it would only fail after
  about 5 s, and the session's own pushes fill the ladder. Unflagged, the
  seeds stay: skipping them always cut the live kept-session manifest
  from 716 SABR URLs to 62 (only the formats YouTube pushed). Guest opens
  always seed.

twitch-search-1 (12-25): Twitch in search, with All / YouTube / Twitch.
- Search had no way to find Twitch channels or streams. Twitch's own
  `searchFor` needs an integrity token; `searchUsers` and `searchStreams`
  answer without one, first page only (docs/inventory/twitch-gql.md).
- `TwitchSource::search` asks both in one GQL request (40 each).
- `/ui/search` gets All / YouTube / Twitch buttons (`source=`). All shows
  a row of Twitch live streams and channels above the YouTube results,
  loaded by htmx from `/ui/search/twitch` so YouTube never waits on
  Twitch; Twitch shows all its live streams, then channels; YouTube is
  the page as before. Cards open `/ui/tw/{login}`, images go through the
  proxy, channel cards count followers.

twitch-feed-1 (12-25): Twitch in the web feed, with All / YouTube / Twitch.
- The owner linked Twitch and found no way to see it in the feed: the web
  feed read only YouTube subscriptions (Twitch was in "Live now" only).
- The feed now merges the follows' stored Twitch broadcasts (live,
  VOD, ended) with the YouTube uploads, newest first; `source=youtube` or
  `source=twitch` shows one service. Links, load more, "new since last
  visit" and the grouped view keep the choice; a one-service view does not
  count as a feed visit. Twitch cards link to the VOD (`/ui/tw/v/{id}`) or
  the channel; groups by Twitch channel work.
- VOD backfill: each live-poller round lists the saved broadcasts of a
  slice of the follows (every follow about every 30 minutes, at most 10
  requests a round) and stores the ones the poller never saw as `vod-{id}`
  items, newest 30 per channel. A VOD the poller's own item names, or the
  archive of the stream live now, is skipped; the poller removes a
  backfilled copy when it learns that VOD id.
- `NewestFeedQuery.service` filters the newest-first query (the app feed
  passes none).

fix-audio-only-video (12-25): audio only loads no video.
- The owner: audio only still showed (and so loaded) the video, only
  smaller. It had capped Shaka at 144p.
- Shaka now leaves the video track out (`manifest.disableVideo`): the
  saved choice applies before the first load, and the button reloads the
  source at the same position, playing or paused as before. A second
  press during that reload keeps the first one's position (it restarted
  at 0 s, paused). The quality picker goes away without video and comes
  back with it.
- The native muxed fallback cannot drop its video; it shows the bar only.
- With SABR the server's session still receives video from YouTube (the
  player no longer fetches it); an audio-only SABR session is a separate
  question (it would not look like the web player's requests).

fix-audio-only-bar (12-25): audio-only mode keeps the player's controls.
- Reported by the owner on a phone: with "Audio only" on, the watch page
  showed no player at all. The video sits in an absolutely placed shell,
  so once the 16:9 box was dropped the slot folded to 0 px and its
  `overflow: hidden` clipped the bar away (since player-extras-1).
- The audio-only slot is now 4rem tall (the controls about 54 px, plus
  the SponsorBlock bar). The browser smoke test now checks the bar's
  height; it failed before the fix (height 0).

android-10 (12-28): playing on in the background.
- The owner's app did not stay alive and showed no media notification.
  Two ways to that were found in the emulator.
- `PlaybackService` was only started with a new video. Android ends it
  some time into a pause, or when the paused app is swiped away; playing
  on then had no service. Now every play starts it.
- Leaving the app or turning the screen off while a video loaded: Android
  cut off the network and it never started. `Playback.loading` now has the
  service in the foreground from the start of a load, with a "Loading"
  notification that Media3's replaces, and keeps the processor awake.
- Tried on Android 16 and 17: both cases, a load that fails, and autoplay
  with the screen off. Without the notification permission too.

android-9 (12-27): watch reports and the ad-break countdown in the app.
- `WatchReporter` sends `/x/watch-report` what the player does with a
  YouTube video: play, pause, seek, a tick every 5 s, and the end, also
  when the user closes it or opens another. A stall is no pause. One
  request at a time, so they arrive in order; a lost one is not repeated.
- Until a video starts, `Playback` asks `/x/sabr-hold/{id}` after 1 s and
  then every 2 s, and the player counts down the wait. It names an ad
  break only when the server does.
- The player already waited 45 s for a manifest, as the web player does.
- Tried in the emulator with a proxy that made up the wait and logged the
  reports: a wait of 43 s still starts. Not tried with a real one.

android-8 (12-25): audio only in the app.
- The owner listens to podcasts where the signal is weak. A button on the
  three player screens, remembered on the device, as in the web player.
- The player turns its video track off (`setTrackTypeDisabled`), so its
  segments are never asked for: `/x/dash`, and YouTube live, whose sound
  has playlists of its own. Twitch mixes both, so there the player gets
  only the `audio_only` variant of the playlist (`SoundOnlyPlaylists`).
- A video of which only the sound was downloaded plays from the device.
- No small window, and the screen may turn off.
- Measured in the emulator by logging its requests: no video after the
  switch, after a seek or after a restart; the picture comes back at the
  same place. Plain links only; not tried with SABR.

android-7b (12-25): wide screens and the release build.
- From 600 dp the tabs are at the side; from 840 dp comments, related
  videos or the chat have a column beside the player.
- Release builds go through R8 and stay unsigned. One signed with a debug
  key was tried in the emulator: sign-in, feed, YouTube, Twitch,
  comments, a download and watching it without a network.
- Counts have a singular ("1 like").

android-7a (12-25): links from other apps.
- The app takes shared text and opens the first address in it, also after
  signing in first. It knows the forms of `youtube_urls.rs`, with start
  times, and Twitch channels and past broadcasts. Links in descriptions
  go the same way.
- Handles, old channel names and clips are looked up by the server
  (`/@/{handle}`, `/c/{name}`, `/user/{name}`, `/clips/{id}`).
- Opening such links directly needs the user's choice in Android's
  settings, since the sites are not ours to verify; the app's settings
  lead there.
- Pages the app cannot show go to a browser, never back to the app.

android-6b (12-25): downloads in the app.
- The watch page offers one file per quality, H.264 where there is one,
  or only the sound. Library has a part with the downloads.
- WorkManager transfers one after another, in a foreground service, and
  goes on where a transfer stopped. Six attempts in a row without a byte,
  or a refusal, end it until the user tries again.
- Picture and sound stay two files in app-private storage, beside the
  video's description; the player merges them. With a network the page is
  current and only the files come from the device.
- Signing out, or a session the server ended, deletes the downloads. The
  app asks before the first.
- No captions without a network. Tried in the emulator, not on a phone.

android-6a (12-25): notifications in the app.
- Channel pages have switches for new videos and for going live; Android
  is asked for its permission with the first one.
- WorkManager (new app dependency, androidx) asks the server every 15
  minutes, Android's shortest interval, and only while a channel is
  chosen. Android may delay it on a phone that lies still.
- News counts as told once it is shown. Turning everything off forgets the
  cursor, so turning it on again does not bring up what happened since.
- A notification opens its video or channel through `renard://play/...`,
  sent to the app's own activity only; the ids in it are checked.
- Tried in the emulator with its clock moved ahead, not over a night on a
  real phone.

api-app-4 (12-25): notifications and video downloads for the app.
- `/x/app/v1/notifications` (A7): new videos and started streams of the
  channels the user chose, since the cursor of the previous answer. The
  choice (`.../notifications/channels`) is stored with the subscription and
  ends with it. A span ends 10 s in the past, so an item being stored
  while it is read is neither lost nor told twice.
- Not told: videos over two days older than their discovery (someone
  subscribed), upcoming ones (they are told when they go live), streams
  that are over again.
- `/x/download/{id}/formats` and `/video` (A5): the picture as a file, sent
  like the audio. The server does not join picture and sound: that would
  need a muxer, and players take two files.
- A slow client no longer ends a download: only the time spent waiting for
  YouTube counts towards the limit of 60 s.
- Downloads use the anonymous stream URLs, so a video that only plays
  signed in cannot be downloaded.

android-5 (12-25): Twitch and live chat in the app.
- A Twitch channel's page plays its stream above its chat and its past
  broadcasts; follow and unfollow are there too. Channels open from the
  feed or by name or link on the new Twitch screen under Account.
- Past broadcasts resume where they stopped, on any device
  (`/x/app/v1/progress`), with their chat replayed at the player's position.
- YouTube live streams show their chat, ended ones its replay.
- Chats follow the newest message until one scrolls up, keep 200 lines,
  and are only connected while they are on screen.
- The Twitch screen links an account (needed to write in chats) and saves
  the ad-free token, which the app does not keep.
- `openapi.json` now has the chat, linking and follow routes. Its test asks
  the chat routes with ids they refuse, as a live chat never ends.
- Tried in the emulator against real streams, without a Twitch account:
  linking, sending and the ad-free token are only covered by tests of the
  server's side. YouTube's chat replay was not opened in the app either; it
  shares the code of Twitch's, which was.

fix-vod-bytes (12-25): more of Twitch's past broadcasts play.
- Twitch sends the playlists of many of them as `binary/octet-stream`
  (seen 12-25: all of one large channel's), and they were refused with 502
  "not a playlist". That label is accepted now, and every playlist must
  start with `#EXTM3U`.

api-app-5 (12-25): what the app needs for Twitch.
- `/x/twitch/session` (G1): status, save and remove of the ad-free token,
  with the settings page's checks. The token is never sent back.
- `/x/app/v1/progress` takes entries with `"service": "twitch"`, and
  `GET /x/app/v1/progress/twitch/{vodId}` answers the position (G2). They are
  rows of `watch_history` like the others: not stored while history is off,
  gone when it is cleared, but left out of `/x/history`, whose entries have
  always been YouTube videos. The web player still keeps its own in
  localStorage.

android-4b (12-25): the library: playlists, history and YouTube cookies.
- Playlists use Piped's routes (`/user/playlists*`, `/playlists/{id}`),
  not `/v1/playlists`, whose pictures are not proxied. The server's own
  and YouTube's playlists share one screen.
- A video opened from a playlist plays in its queue: each video once, more
  pages as they are needed, then the related videos as before. A playlist
  whose positions are not remembered neither resumes nor records.
- Cookies are sent to the server and kept nowhere in the app.
  `openapi.json` now has the cookie and `/x/playlist-prefs` routes.

fix-user-playlists (12-25): `GET /user/playlists` stays private.
- It was sent as `public, max-age=600`, the value meant for the channel
  pages under `/user/{name}`: a shared cache in front of the server could
  have given one user's list to another. The example nginx config caches
  pictures only. Now `private, no-store`, like the other per-user answers.
- Its pictures go through the image proxy; clients loaded them from
  YouTube before.

android-4a (12-25): comments, transcript and settings in the app.
- Links in descriptions and comments open in the app where it can (times
  jump, videos and channels), else in the browser; YouTube's redirect
  links are unwrapped, and only http(s) is opened.
- Preferences are the web UI's (`/x/preferences`, now in `openapi.json`
  with `/x/transcript`); the last known ones are kept for offline starts.
  Skipping is set per device, as in the web player.
- Autoplay goes on in the background too. The codec and buffer
  preferences are not used by the app.

android-3 (12-25): the app plays YouTube videos.
- One ExoPlayer (Media3) for the whole app, in `Playback`; the service
  only shows it to the system. It plays on under other screens (mini
  player), in the small window and with the screen off.
- The session goes with every media request, to the server's own origin
  only. If the stream dies, the plain manifest is tried once.
- Skipping follows the web player's defaults, resuming its limits.
  Progress is stored on the phone first, so none is lost offline.
- Emulator, as a guest: video, live, chapters, skip, fullscreen, resume,
  offline. YouTube answered 403 inside some videos without a PO token,
  for plain requests too; the app then offers to try again.
- `openapi.json` describes the watch bundle's lists.

fix-kept-dash (12-25): the kept viewer's manifest is built from their own streams.
- Live (install agent, after fix-kept-streams): `/x/dash` answered 500
  and the player fell back to one progressive stream. The kept-first
  attempt passed `Streams::default()`, but the MPD takes each format's
  metadata (width, codecs, duration) from `Streams`, so it matched
  nothing and answered 503; the guest fallback then met the bot check.
  The on-wall retry (yt-auth-4) passed empty streams too and could never
  have built a manifest.
- Both now fetch the viewer's streams signed in and build from those;
  the plain fallback (and `?plain=1`) for a kept viewer uses them too. A
  failed kept fetch logs why before the guest path.
- `SabrServe::open_stream_fetched` opens from that answer, so there is
  still one signed-in player fetch per manifest (a credentialed answer is
  never cached and keeps its SABR inputs).
- Checked with the live kept-session test: 716 SABR URLs, segments load.
- Left: the SABR open still makes a guest fetch to seed each format's
  index from plain URLs; from a flagged address it fails (about 5 s) and
  the open goes on without the seeds.

api-app-3 (12-25): what the app's player needs.
- `GET /x/app/v1/watch/{id}`: one answer with the video, its channel,
  where to play it, chapters, captions, the user's position, chat, up next,
  SponsorBlock and DeArrow. Fetched as the viewer, like the web page, so
  a video that bot-checks guests works with the viewer's own session.
- The extras come from other servers: 4 s at most, and null when missing.
- `POST /x/app/v1/progress`: progress recorded offline, up to 50 entries
  with their time. A stored newer watch wins; a future time counts as now.
- SABR segments answer only the viewer's own header: now tested.

fix-image-scheme (12-25): channel pictures without a scheme are proxied.
- YouTube sends some channel pictures in search results as
  `//yt3.ggpht.com/...`. `/search` passed them on unproxied, so the app
  showed none, and the web UI refused them. `proxied_url` and the web's
  `image_src` now read them as `https`.

android-2 (12-25): feed, channels and search in the app.
- The feed's newest page replaces the cached one (Room) on each refresh,
  older pages are appended; offline the last state is shown with the
  reason. The delta sync of `/x/feed` is left for notifications.
- Live channels are pinned above the unfiltered feed. One card type for
  YouTube and Twitch; `Pager` pages search results and channel tabs.
- A 401 without a code counts as signed out too: the Piped routes have no
  codes. Signing out or being signed out drops the cache.

android-1 (12-25): the Android app starts (`android/`, see its README).
- Kotlin, Compose with Material 3 in the Ember colours, OkHttp, DataStore;
  one activity, dependencies wired by hand. Screens: sign-in and "me".
- Signs in through `/x/app/v1/sessions` under the device's name; the token
  is encrypted with a Keystore key and left out of backups. `https` only.
- Android 17 silently drops connections to the local network without a
  permission. Found on the emulator: the app now explains and asks.
- `ContractTest` checks the hand-written models against
  `docs/openapi.json`. The server builds without `android/`.

api-app-2 (12-25): device sessions and a newest-first feed.
- `POST /x/app/v1/sessions` signs a named device in (same limiter and
  password check as `/login`, open through the login gate); `GET` lists
  every session of the user, `DELETE .../{id}` revokes one. A wrong
  password has the code `bad_credentials`.
- Migration `device_sessions`: `sessions.device_name` and `renew_secs`. A
  device session's expiry moves on with each use; web and Piped sessions
  keep their fixed one. The cap of 50 sessions now removes the least
  recently used, not the oldest.
- `GET /x/app/v1/feed`: newest upload first, `before` paging, `group` and
  `hideWatched`. `syncCursor` is where `/x/feed` continues with later
  discoveries. Migration `feed_items_uploaded`: the index for it.

api-app-1 (12-25): the first API step for the Android app.
- `GET /x/app/v1/me` (login session only): account, YouTube state
  (`unavailable`, `none`, `saved`, `kept`, `expired`), linked Twitch
  logins, server features. `renewedAt` is kept in memory: the database's
  `updated_at` stays the user's save time.
- `/x/` errors gain `code`, added by one middleware around the API router
  (and by the login gate, which answers before it). Piped and `/v1/`
  bodies are unchanged.
- `/x/` answers without a `Cache-Control` of their own are `private,
  no-store`, except the shared ones (`/x/openapi.json`, `/x/streams/`,
  `/x/channels/`): a new route is private until it is listed there.

fix-kept-streams (12-25): kept viewers skip the guest fetch.
- Live (install agent): the player's `/streams` call met the guest bot
  check five times (12.5 s) before the manifest, which then made its own
  guest fetch first too.
- `api::viewer_streams`: a viewer whose session the keeper holds is
  fetched as themselves at once; others as a guest with one signed-in
  retry after a wall. Used by `/streams`, the watch page and (for kept
  viewers) the manifest, which opens their SABR stream without the
  guest fetch; prefetch skips the guest streams for them.
- A signed-in `/streams` answer is `private, no-store`; every `/streams`
  answer has `Vary: Cookie, Authorization`; the cache middleware keeps
  a handler's own `Cache-Control`.

repo-public-1 (12-25): the repository is set up for outside contributors.
- `AGENTS.md` is the contributor and agent guide (layout after the
  owner's Foxden repository): files to read, working notes in
  `.agent-tmp/`, the change process and checks, the "never" list. The
  old one described one private build container (helpers, builders,
  disk rules); local workflow now lives in the agents' own memory.
  `CLAUDE.md` points at it.
- `docs/dev-environment.md`: the test database, browser runner, botguard,
  Chromium/Xvfb and sign-in folders the ignored tests need.
- The browser tests no longer default to a machine path; the smoke test
  runs when `RENARD_BROWSER_RUNNER` is set (or must, with
  `RENARD_REQUIRE_BROWSER=1`) and otherwise passes with a note.
- `PROGRESS.md` removed (per-session state); its open items are in
  `PLAN.md` "Open items". No host names in the docs.

fix-kept-web (12-25): the web player plays as the signed-in viewer.
- Bug (install agent, live): `rp_session` was `Path=/ui`, so the player's
  `/streams`, `/x/dash` and `/proxy/sabr` requests never carried it and
  every signed-in viewer played as a guest, kept session or not.
- The cookie is now `Path=/`; login and logout also expire the old
  `/ui` cookie (two cookies on `/ui` would be rejected). Existing
  sessions need one sign-in again.
- The keeper logs taking a session over and each cookie write-back
  (`updated_at` stays the user's save time on purpose; a DB test pins it).

sabr-web-6 (12-25): WEB requests present the keeper's browser.
- rustypipe patch 21: `BrowserProfile` (stated by the keeper, default
  Chrome 159 Linux) drives the desktop WEB user agent, client hints,
  fetch metadata and context; `Authorization` is the browser's (one hash
  per API cookie over the login's user id, `_u`); the player sends the
  browser's playback context. Live: logged_in = 1, a signed-in SABR
  session with status 1 on all 26 answers.
- SABR transport: `with_browser_headers` (Accept */*, no content type,
  cross-site fetch metadata, client hints) for WEB sessions.

sabr-web-5 (12-24): WEB sessions behave like the browser.
- Second capture (manual 1080p pick, seek, next video) plus live
  variants of Renard's session showed: the browser never sends field 4;
  it seeks by player time (28) and keeps its old buffered ranges; a hand
  pick is reported as state 13 (ms since), 14 = 2, 16 and 21 (the
  resolution) and lasts across videos; 17 only on seek requests.
- Renard's WEB sessions now: no field 4 (live: playback, a seek and a
  format switch without it); the pinned video's resolution reported as a
  manual pick; state 57 = the previous request's header wait; redirects
  to the target URL with its own query (`redirect_target`), minus cpn,
  cver, rn, alr.
- Kept: preferred formats (16/17). Without 17 YouTube honours the
  resolution but keeps its own codec (AV1 398 for H.264 136 asked), and
  Renard's player needs the exact format. Not built: field 6 (seen on 2
  of 20 videos, meaning unknown), streamer context 4, browser pacing.
- Live: 30 + 30 segments with a seek and a 247 -> 136 switch, protection
  status 1 throughout.

sabr-end-log (12-29, owner: "Yes" to the two logging changes): a dead SABR stream says why, once.
- Foxden's relay retried a dead stream's segments about 130 times a second:
  8678 `GET /proxy/sabr/* 502` WARN lines in one minute, and no line said
  why the stream had died (the 91-byte body matched only
  `session:transport`).
- `StreamSource` (sabr_serve.rs) writes one WARN per stream the first time
  a request learns the session ended: `sabr: the stream for {id} ended
  ({kind}, {detail}); its later segments answer 502`.
  `stream_end_detail` (sabr_proxy.rs) gives the kind label plus only
  Renard's own words: the transport tag, the HTTP status, the protection
  status, a cut server error tag. reqwest's error text names the request
  URL with YouTube's signed query, so it is never logged (the comment in
  sabr/src/transport.rs saying otherwise is wrong; left for a sabr change).
- The access log keeps a `/proxy/sabr/*` 502 at INFO (`access_level`);
  every other 5xx, a segment's 504 included, still warns.

feed-thumb-fallback (12-29, owner: "Yes" to the field): `/x/feed` items name a signed hqdefault picture.
- Foxden's `/proxy/vi/{id}/hq720_custom_N.jpg` thumbnails answered 404 on
  first fetch. `/x/feed` serves the thumbnail URL stored when the video was
  found, and the custom picture's YouTube `sqp` query on it may no longer
  be accepted (inferred, not probed). A client cannot build its own
  fallback: every proxied image needs the server's `qhash`.
- `render_items` (x_feed.rs, `/x/feed` and `/x/feed/items`) adds
  `thumbnailFallback`: the proxied, signed `i.ytimg.com/vi/{id}/hqdefault.jpg`
  for a YouTube item with a valid id, null for Twitch. `thumbnail` is unchanged.
- openapi.json documents the field.

docs-signed-in (12-29, owner: update the README and docs, recommend the signed-in path, add wiki pages):
- README: current features (signed-in playback, Android app, `/x/` API and
  API keys) and a "Recommended setup: signed-in playback" section.
- INSTALL.md: new "Recommended: signed-in playback" section (botguard,
  session keeper, saved cookies, how to check it); botguard and the keeper
  are no longer headed "optional"; the container note says the image lacks
  botguard and Chromium; troubleshooting for "Sign in to confirm you're
  not a bot"; API keys under the extras.
- ARCHITECTURE.md: the `sabr` crate, `sources` in use, signed-in fetch
  order, current background tasks, the Android app.
- openapi.json: `/x/dash/{videoId}.mpd` was missing; added, with the SABR
  reading rules (one reader, 502 = ended, 120 s idle, mp4/webm sets).
- DECISIONS.md: the recommendation. `config.example.toml` comments still
  say "Optional" (config files left alone).
- Wiki (github.com/lordkitsuna/Renard/wiki): Home, Signed-in playback,
  Clients and API, Troubleshooting.

audit-1 (12-29, owner: correctness audit by section, fixed in branches, merged and checked here):
- 8 sections audited for code that doesn't do what it says, code never
  called, and quietly dropped errors: sabr; extractor + model; sources +
  relay; proxy + server + auth; db + api accounts/library; api YouTube
  playback; api feeds/Twitch/chat; web + JS. Commits `audit-*`.
- Among the fixes: proxy Range underflow on `clen=0`; shutdown when the
  Ctrl-C handler fails; background-loop DB failures now logged; SABR end
  cause lost on a full queue; protobuf field-number wrap and sidx
  overflow; PO token map never pruned; comment continuation visitor; dub
  audio overwriting the original's init fallback; guest token re-minting
  given to signed-in desktop sessions; cookie storage errors logged;
  playlist renumbering under the primary key, concurrent appends, the
  5000 cap across batches, import cap before create; Retry-After rounding;
  API key revoke failure shown; url_decode keeps UTF-8; late JS answers
  dropped after navigation; forced autoplay mute not saved; channel emotes
  win over globals; chat send DB error no longer "relink"; Atom `updated`
  as RFC 3339; Twitch `/me` text and emote ranges; device-flow and revoke
  answers; VOD cursor; YouTube chat removals; emote host allowlist;
  YouTube chat client timeouts; many misplaced or stale doc comments.
- Not merged: the extractor's "serve stale on a bot wall" change (it would
  skip the signed-in retry; owner to decide).
- Reported findings that need the owner: `.agent-tmp/AUDIT.md` summary,
  listed to the owner.

audit-perf (12-29, owner: performance audit by section, fixed in branches, merged and checked here):
- Same 8 sections as audit-1, commits `perf-*`. Fixes keep behaviour.
- SABR: UMP parts are `Bytes` slices (media copied twice instead of four
  times); segment buffers reserve the announced length (a cached segment
  no longer holds up to twice its size against the 64 MiB cap); each
  segment answer reads one cached mime type instead of copying every
  format's timeline under the stream lock; seed and init range fetches
  share one upstream client.
- Extractor: fresh and stale caches share one `Arc` per value; a real
  `channel_by_name` answer also fills the `channel` cache (the `/@handle`
  redirect no longer fetches the channel twice); a VISIONOS player failure
  refetches the player only, not the details.
- Relays: concurrent SponsorBlock and DeArrow misses for one key share one
  upstream request (test `relay/tests/coalescing.rs`). Twitch IRC tags are
  borrowed; the YouTube chat fallback moves the page instead of copying it.
- Database: `session_user` is one statement (read and refresh); an API key
  stamped within 30 s skips the stamp; group lists are two queries, not
  one per group; playlist appends are one INSERT per batch; LibreTube sync
  reads one subscription instead of all.
- Feeds: stored items grouped by a channel index (was a scan per row);
  Twitch global and channel emotes fetched together; payloads read
  without a deep copy.
- Server: the access log copies only the path (not the query).
- Web: Twitch pages load the versioned (cached) Shaka URL; Back/forward
  releases players and chat the restore detached; the chat reply-name map
  is capped at 2000; replay batches scroll once; normalize disconnects the
  previous video's audio graph.
- Network tests and the browser smoke deferred to the batch run before the
  next deploy. Reported findings: `.agent-tmp/AUDIT-PERF.md`.

audit-sec (12-30, owner: security audit by section, fixed in branches, merged and checked here):
- Same 8 sections, commits `sec-*`. No high-severity finding.
- SABR: reqwest errors lose their URL at the source; server times add
  saturating; protection statuses, part types and LRU entries bounded.
- Extractor: browser profile dirs created 0700; `KeptSession` Debug hides
  the cookie; botguard expiry math cannot panic.
- Sources/relay: the usher URL is built from a checked login only; Twitch
  token Debug redacted; relay bodies capped at 8 MiB, emote lists at
  16 MiB; VOD chat cursor math saturates.
- Server: config parse errors give the line number, never the line.
- Accounts: account-deletion password guesses count against the login
  limit (429); IPv6 clients count as their /64 for login and register
  limits; the limiter evicts the fewest-failure entry first; group-channel
  queries check the owner in SQL.
- Playback: a guest bucket never gets a signed-in SABR stream; seed and
  init range GETs go to allowlisted https hosts only; the audio download
  host is parsed, not split; a bad mime falls back to octet-stream; the
  cookie paste refuses control characters, `;` and `=` in names.
- Feeds: `/feed`, `/feed/rss`, `/subscriptions`, `/subscribed` send
  `private, no-store`; Atom content is `type="text"`; `/channel/{id}`
  checks the id before redirecting; unlink deletes an unreadable row.
- Web: description links to `youtube.com//host` stay external; the
  YouTube-path routes get the security headers.
- Merge: `/sponsors` lists capped at 32 names of 40 chars (400).
- Network tests and the browser smoke deferred to the batch run before the
  next deploy. Reported findings: `.agent-tmp/AUDIT-SEC.md`.

decisions-b1 (12-30, owner: the numbered decision list, all as recommended):
- 20: `SendLimiter::attempt` checks and counts under one lock; both chat
  send paths use it (two sends at once cannot both take the last slot).
- 26: the access log keeps only the prefix of `/proxy/videoplayback/`,
  `/proxy/api/manifest/`, `/proxy/twitch/` and `/proxy/twitchvod/` paths
  (signatures and segment tokens), like `/proxy/sabr/`.
- 27: `StreamerContext`, `NextRequestPolicy` and `SabrRedirect` print
  sizes or the host in `Debug`, never the token, cookie or signed URL.
- 31: "hide watched" asks the database only about the feed's own ids
  (`watched_video_ids(user, ids)`, `= ANY`), not the whole history.
- 44: the web `/@handle` route passes the handle with its `@`, so the
  extractor resolves `/@name`, not the legacy `/user/name`; the test stub
  now requires the `@`.
- 48: the Piped per-user routes (`/feed`, `/feed/rss`, `/subscriptions`,
  `/subscribed`, `/subscribe`, `/unsubscribe`, `/import*`, `/register`,
  `/login`, `/logout`, `/user/delete`) are `private, no-store` in the
  middleware too; `/channel/{id}` answers `Vary: Accept`.
- 51: DECISIONS.md: `qhash` is 128 bits (32 hex), not 32 bits.
- 54: dead `proto::expect_fixed32` removed (the other reported dead code
  is covered by tests and stays).
- Smoke: `watch_reports_sent` clears this browser's saved position before
  its load (a resume to 66 s preceded the check's seek); the check also
  records the video's state when it seeks. Confirmed at the next batch run.

decisions-b2 (12-30, owner's decision list, as recommended):
- 2/3: `ServerConfig::secret_warnings`: a `[proxy] hash_secret` under 32
  characters and an unset `[twitch] token_key` are warned about at
  startup and by `check-config` (never quoting the secret); nothing is
  refused. `MIN_SECRET_CHARS` shared with the `token_key` check.
- 50: proxy Range: suffix ranges served, unsatisfiable ranges 416 with
  `Content-Range: bytes */CLEN`; an unfollowed upstream 3xx (and the
  `/twitchvod` redirect refusal) is 502 on every route
  (`proxy_error::refuse_redirect`). docs/inventory/proxy.md.
- 53: the sabr crate's poisoned-lock recovery is one helper,
  `lock_or_recover` (same behaviour).
- 55: history pages key on (watch millisecond, video id): `list_history`
  takes the previous page's last id; `/x/history` takes `beforeId` and
  answers `nextBeforeId` (openapi.json), the web "Older" link carries
  `before_id`. Old cursors without the id still work.
- 56: SABR index seeds take metadata and plain URLs from the original
  audio track only (a dub shares the itag, not the byte ranges), and
  match the plain answer's file by `xtags` too.

decisions-c (12-30, owner's decision list; deploy/ and the migration approved):
- 10: `deploy/renard.service`: `StateDirectoryMode=0700`, `UMask=0077`
  (the data dir holds Chromium profiles with YouTube session material).
- 36: `deploy/nginx.example.conf` compresses Renard's text answers with
  gzip (scripts as `text/javascript`, DASH manifests, HLS playlists,
  feeds, captions, JSON), with a brotli block for the ngx_brotli module
  (owner: brotli too, for clients that support it); media, images, SABR
  segments and `text/event-stream` left out. INSTALL.md says how to load
  the module. Not checked with `nginx -t` here (no nginx on the dev box).
- 35: migration `20261230000001_index_cleanup`: index for the
  subscription cascade into `subscription_group_channels`; the two
  indexes that repeated a primary key dropped. DB test; db.md.
- nginx example: `ssl_min_version TLSv1.2;` (no such nginx directive;
  `nginx -t` refused the file) is now `ssl_protocols TLSv1.2 TLSv1.3;`
  (owner approved 12-30).

decisions-g (12-30, owner decision 49: one request to 7TV approved):
- 7TV emotes never loaded: the client asked `7tv.app/v3/cosmetics/...`.
  One request to `7tv.io/v3/emote-sets/global` confirmed the real
  endpoint and shape; `parse_7tv_emote_set` reads it (2x WEBP > PNG >
  GIF, zero-width from `flags` bit 0, file names without paths) and the
  user document's `emote_set` (inferred, not seen yet). Chat asset
  failures other than 404 are logged now; `net_7tv_chat_assets` fails
  instead of skipping when the global fetch fails. twitch-chat.md.

decisions-def (12-30, the rest of the owner's decision list, all as
recommended; seven agents in worktrees, merged and checked by me):
- d1 (4, 5, 6, 7, 40): one download per client address (429), a download
  whose reader takes nothing for 60 s is dropped (`download_pump`); the
  no-account feed/subscriptions routes share a burst of 6, then one per
  20 s (429); at most 4 chat streams per user or guest address (429);
  guests hold at most 4 of the 16 SABR slots (`max_guest_streams`); the
  extractor's breaker is checked again after a queued call's wait.
- d2 (16, 17, 38, 47): 200 playlists per user (`DbError::LimitReached`,
  400 in Piped shape) and paced import fetches (4 at once, one start per
  50 ms); new usernames trimmed, ASCII letters, digits and `_-.` only
  (old names still sign in); one session lookup per request
  (`session_memo`, `ResolvedWebSession`), `last_used_at` written at most
  once a minute; account database failures are logged and answered 503
  (credential checks, login gate, web session, preferences) instead of
  signed-out or default answers.
- d3 (22, 46): `StreamLimits::max_assembling_bytes` (64 MiB of
  half-received segments per stream, reasoning in sabr-wire.md), mint
  timeout 20 s; eviction no longer breaks the byte-anchor walk (real bug:
  segments after a backward seek were cached under YouTube's numbers;
  `stream_len` kept past eviction, anchors kept in offset order).
- e1 (11, 30, 32, 33, 37, 39): Twitch clients follow redirects only to
  https Twitch hosts (and https on the same host, for the emote APIs on the
  same client); the stored feed is one `LIMIT 500` over all channels; the
  no-account feed uses fresh stored rows; a Twitch VOD opens with metadata
  only (`vod_details`, token + master at playback via `vod_master`); RYD
  cached 1 h; the comment token of a guest `/streams` answer is kept 10 min.
- e2 (1, 43, 52): a read-only feed token (`feed_tokens` table, migration
  20261230000002, `/x/feed-token`, `rft_…` in `/feed/rss?authToken=`;
  session tokens still work there; an "RSS feed" section in settings shows
  the link once); Back restores the watch/Twitch page's player and chat
  (`htmx:historyRestore` and bfcache `pageshow` re-run the guarded boot;
  smoke step `back_restore`); openapi.json covers the admin, import/export
  and HLS variant routes, every `/x/` path names its `/config` extension
  (seven new extension names), checked by `openapi_tests.rs`.
- f1 (8, 9, 23, 24, 34): Chromium over `--remote-debugging-pipe` (no TCP
  DevTools port; `cdp.rs`, descriptors placed in `pre_exec`); Xvfb with
  `-auth` and an Xauthority file written directly (0600, in the 0700
  profile); 30 s per DevTools call, a timed-out keeper browser is killed and
  started fresh on the next call; the attestor refreshes only while a guest
  used SABR in the last hour (`Extractor::note_guest_sabr`); item flags were
  already recorded from guest fetches only (test added).
- f2 (28, 29): the watch page's signed-in player answer is handed to the
  same viewer's `/x/dash` for 60 s (`player_handoff`, taken once); SABR
  manifest URLs signed with a prepared query hash and written into one
  buffer (byte-identical: golden MPD and the old recipe in tests; 30,000
  URLs 160 → ~70 ms in debug), manifests of 2,000+ URLs built in
  `spawn_blocking`.
- Merge fixes: `/x/dash` guest-SABR note uses `as_viewer`; the login gate
  combines the feed-token check with the 503 on database failures.

sabr-4k-cap (12-31, bug report from live: a 2160p AV1 video stopped at
the same point in every session, `session:segment_too_large`):
- One 401 segment passed the 16 MiB per-segment cap (segment 25 was
  11.45 MB). Per-segment cap 16 → 48 MiB (session and stream), cache
  per stream 64 → 96 MiB, half-received cap 64 → 96 MiB (two maximal
  segments). Test `a_twenty_megabyte_segment_fits_the_default_limits`
  failed before (`SessionFailed(SegmentTooLarge)`); sabr-wire.md.

fix-resume-refetch (12-31, live report: a resumed video fell back to links
that die after a minute):
- Renard drops an idle SABR stream after 2 min, so after a pause the app
  loaded the manifest again and Renard asked YouTube for the same video
  again as the same account. YouTube answered those repeats "Video
  unavailable" (two videos, after a 34-minute and a four-minute pause,
  five and three times), while first requests for other
  videos kept working; the guest fallback (IOS links, bot-walled address)
  then answered 403 after about a minute.
- `kept_answers`: each signed-in answer is kept per (viewer, video) for up
  to 3 h while its links live 10 min more; `/x/dash` and `/streams` answer
  a repeat from it, as a browser keeps playing from its one answer.
  Dropped when the viewer's cookies change or its SABR stream does not
  open. api.md, tests.md.
