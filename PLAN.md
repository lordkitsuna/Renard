# Architecture

Single binary `rustpiped` + PostgreSQL (the only external service).

- `crates/model` — API JSON types (serde), no I/O.
- `crates/extractor` — `Extractor` trait + rustypipe impl (PO tokens via rustypipe-botguard).
- `crates/db` — sqlx pool, embedded migrations, runtime queries.
- `crates/api` — axum JSON handlers (the Piped-compatible public API).
- `crates/proxy` — stream/image proxy replacing piped-proxy.
- `crates/web` — maud server-rendered pages + embedded static assets.
- `crates/server` — the `rustpiped` binary: config, wiring, startup.

# Decisions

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

# Phases

Each sub-step fits one session.

## 1 — model + extractor (first vertical slice: /streams/{id})
- 1.0 spike: rustypipe crates.io 0.11.4 vs codeberg main (git dep): does it return playable streams today, and does it expose serverAbrStreamingUrl / ustreamerConfig / SABR formats? Decide: crates.io, git dep, or local patch. No production code.
- 1.1 crates/model: StreamInfo + stream/format/subtitle types for /streams/{id}; deps serde, serde_json, thiserror.
- 1.2 crates/extractor: async `Extractor` trait + rustypipe impl, PO tokens via rustypipe-botguard.
- 1.3 end-to-end test: /streams/{videoId} from rustypipe into the model (network test, gated).

## 2 — proxy
- 2.1 videoplayback fetch + passthrough (range/host; 200→206 range correction).
- 2.2 image proxy.
- 2.3 DASH/HLS manifest rewriting (localize_url).
- 2.4 allowlist + header policy (8 domains, filtered header forwarding, CORS, qhash).
- 2.5 streamed POST passthrough for SABR/UMP (client body forwarded, not buffered).

## 3 — server + public API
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

## Split method (3.6r* file splits)
- Split a large `convert*.rs` into a directory module: `mod.rs` holds only the module docs, the `mod` declarations and `pub use` re-exports (the crate's API surface), leaf files are produced by whole line-range cuts at top-level item boundaries (each fn keeps its `///` docs, never cut inside an item).
- Unit tests move whole to a sibling `tests.rs` (de-indented; `#[cfg(test)] mod tests;` in `mod.rs`); each leaf file gets only the imports it actually uses.
- Visibility and imports are changed only in response to compiler errors (cross-module calls via module paths per STYLE.md).
- Verify nothing lost: fn and `#[test]` counts summed over the split files equal the pre-split counts; standard checks green with per-binary test counts unchanged.

# Inventory: relay (3.11a; facts verified in Piped-Backend + LibreTube, do not re-research)
- SponsorBlock (SponsorBlockUtils.java), privacy-preserving: hash = lowercase hex SHA-256(video id); GET {server}/api/skipSegments/{first 4 hex}?categories={urlencoded JSON array}[&actionTypes={urlencoded}]. Servers tried in order; on 200 parse the JSON array and return the element with "videoID" == video id (case-insensitive) as RAW JSON (LibreTube reads segments[].UUID, actionType, category, description, locked, segment, userID, videoDuration, votes — passthrough keeps every field); no element → `{}`; non-200/error → next server; all fail → error "All SponsorBlock servers are down".
- DeArrow (SponsorBlockUtils.java): GET {server}/api/branding/{hash4} → JSON object keyed by video id; per id, servers tried in order on error.
  - Found: take the id's object; for every "thumbnails" entry with "original" == false set "thumbnail" = proxied https://dearrow-thumb.ajay.app/api/v1/getThumbnail?videoID={id}&time={timestamp}; the relay crate must NOT depend on proxy — the caller passes a `fn(&str) -> String` rewrite (3.11b passes the proxy helper).
  - Not found (200 but id missing): `{"titles": [], "thumbnails": [], "videoDuration": null, "randomTime": alea(id)}`.
  - All servers failed for that id: value is null.
- Alea (Alea.java): Alea PRNG, first next() value; Java semantics — mash runs over UTF-16 code units, n is i64 from 0xefc8249d, `n = h as i64` truncates toward zero, c is i32 from 1. References: alea("dQw4w9WgXcQ") = 0.5678500605281442, alea("jNQXAC9IVRw") = 0.8537647312041372.
- LibreTube Piped-mode DeArrowContent needs keys: thumbnails, titles, randomTime, videoDuration.
- Config (code defaults only; wiring in 3.7d): `RelayConfig { sponsorblock_servers: ["https://sponsor.ajay.app", "https://sponsorblock.kavin.rocks"], cache_ttl: 1h, max_entries: 10_000, max_dearrow_ids: 50 }`.
- Caching: moka future caches (sponsors: key video id + categories + action types; dearrow: per id), TTL 1h; errors never cached.

# Inventory: errors
Piped's error body is a single JSON field `error` (String), serialized from an `IStatusCode` impl; status codes come from the impl (`getStatusCode()`), via `ExceptionHandler.handle` (utils/ExceptionHandler.java:16-42).
- Error body field: `error` (String) — utils/resp/SimpleErrorMessage.java:5 (`record SimpleErrorMessage(String error)`); utils/resp/InvalidRequestResponse.java:6 (`public String error`, default `"Invalid request sent."` at line 11).
- 400: `InvalidRequestResponse` (utils/resp/InvalidRequestResponse.java, `getStatusCode()` 400); thrown for unknown service via utils/ExceptionHandler.java:28-33 (`"Invalid parameter provided, unknown service"`).
- 401: `AuthenticationFailureResponse` (`"An invalid Session ID was provided."`), `IncorrectCredentialsResponse` (utils/resp/, phase 4).
- 500: `SimpleErrorMessage` — utils/resp/SimpleErrorMessage.java:9 (`getStatusCode()` returns 500); any other unhandled error.
- (a) video unavailable/private/age-restricted: `ContentNotAvailableException` is returned as-is (utils/ExceptionHandler.java:25) — status code for this case UNVERIFIED (handler-dependent `ErrorResponse(code, content)`, utils/ExceptionHandler.java:53-59).
- (b) not found: UNVERIFIED (no 404 seen in utils/ or server/).
- (c) any other error: 500 via `SimpleErrorMessage` (utils/resp/SimpleErrorMessage.java:9).
- rustpiped mapping (3.3): invalid video ID → 400, not found → 404, unavailable → 500 (body message = the reason), upstream → 502; body `{"error": <kind>, "message": <text>}` (Piped's body is `{"error": <text>}` only).

## 4 — db + accounts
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

## 5 — web frontend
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

### Phase 5 backlog (owner decisions, restored 2026-11-13)
- Web UI: playlist page GET /ui/playlist/{id} — search cards already link to /ui/playlist/<list=> (5c-1, crates/web/src/search.rs:80) but no such route exists; build the playlist page and fix the dead link. (done, above)
- Web UI: feed options — hide watched and new-since-last-visit marker (5f polish item; 5e-1 ships only the group-by-channel toggle and live-first ordering). (done, above: 5f-3)
- player.js is over the ~300-line limit (944 lines); split it the next time the player is touched. (5f-1 done, above: player-mini.js split; player.js 944 → 845, still over.)

Notes:
- No-JS fallback: the Ios client returns no muxed streams (spike 1.0), so it must come from HLS or a different client.
- SABR: the Streams model already has `serverAbrStreamingUrl`/`videoPlaybackUstreamerConfig` (always null) — fill when rustypipe is patched.

## 6 — import + packaging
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

## 7 — extras (one sub-step each, per the feature table)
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

# Inventory: API

Contract spec: `https://raw.githubusercontent.com/TeamPiped/OpenAPI/main/swagger.yaml`
(referenced by `reference/documentation/content/docs/api-documentation/index.md:21`; no local copy in the repos).
11 operations:

| METHOD | path | params | response schema | auth |
|--------|------|--------|-----------------|------|
| GET | /trending | region (query) | StreamItem[] | no |
| GET | /streams/{videoId} | videoId (path) | VideoInfo | no |
| GET | /channel/{channelId} | channelId (path) | ChannelInfo | no |
| GET | /c/{name} | name (path) | ChannelInfo | no |
| GET | /user/{username} | username (path) | ChannelInfo | no |
| GET | /nextpage/channel/{channelId} | channelId (path), nextpage (query) | StreamsPage | no |
| GET | /comments/{videoId} | videoId (path) | CommentsPage | no |
| GET | /nextpage/comments/{videoId} | videoId (path), nextpage (query) | CommentsPage | no |
| GET | /search | q (query), filter (query) | SearchPage | no |
| GET | /nextpage/search | nextpage, q, filter (query) | SearchPage | no |
| GET | /feed/unauthenticated | channels (query, array) | StreamItem[] | no |

Response shapes come from the backend Java classes (see crates/model), not the swagger, which is stale.

Note: the old backend also serves additive endpoints not in the spec — /suggestions, /playlist/{playlistId}, /version, /sponsors/{videoId}, /dearrow, /webhooks/pubsub (GET+POST), auth endpoints — see ServerLauncher.java (Inventory: config & jobs). They are covered in phases 3–7 and break nothing.

# Inventory: API routes

Source: `reference/Piped-Backend/.../server/ServerLauncher.java` (51 routes) and `reference/LibreTube/.../api/` (PipedAuthApi, ExternalApi, LibreTubeSyncServerApi; 62 calls). Priority: P1 = called by LibreTube; P2 = served by Piped, not called by LibreTube; EXT = LibreTube calls a non-Piped host (listed below, not our routes).

| Route | Piped handler (file:line) | LibreTube call | Priority |
|-------|---------------------------|----------------|----------|
| POST /register | UserHandlers.registerResponse() (ServerLauncher.java:252) | register (PipedAuthApi.kt:26) | P1 |
| POST /login | UserHandlers.loginResponse() (ServerLauncher.java:261) | login (PipedAuthApi.kt:23) | P1 |
| POST /user/delete | UserHandlers.deleteUserResponse() (ServerLauncher.java:463) | deleteAccount (PipedAuthApi.kt:29) | P1 |
| POST /user/playlists/create | AuthPlaylistHandlers.createPlaylist() (ServerLauncher.java:376) | createPlaylist (PipedAuthApi.kt:84) | P1 |
| PATCH /user/playlists/description | AuthPlaylistHandlers.editPlaylistDescriptionResponse() (ServerLauncher.java:383) | changePlaylistDescription (PipedAuthApi.kt:74) | P1 |
| GET /user/playlists | AuthPlaylistHandlers.playlistsResponse() (ServerLauncher.java:395) | getUserPlaylists (PipedAuthApi.kt:66) | P1 |
| POST /user/playlists/add | AuthPlaylistHandlers.addToPlaylistResponse() (ServerLauncher.java:401) | addToPlaylist (PipedAuthApi.kt:89) | P1 |
| POST /user/playlists/remove | AuthPlaylistHandlers.removeFromPlaylistResponse() (ServerLauncher.java:422) | removeFromPlaylist (PipedAuthApi.kt:94) | P1 |
| POST /user/playlists/rename | AuthPlaylistHandlers.renamePlaylistResponse() (ServerLauncher.java:439) | renamePlaylist (PipedAuthApi.kt:69) | P1 |
| POST /user/playlists/delete | AuthPlaylistHandlers.deletePlaylistResponse() (ServerLauncher.java:448) | deletePlaylist (PipedAuthApi.kt:79) | P1 |
| POST /subscribe | FeedHandlers.subscribeResponse() (ServerLauncher.java:269) | subscribe (PipedAuthApi.kt:45) | P1 |
| POST /unsubscribe | FeedHandlers.unsubscribeResponse() (ServerLauncher.java:279) | unsubscribe (PipedAuthApi.kt:50) | P1 |
| GET /subscribed | FeedHandlers.isSubscribedResponse() (ServerLauncher.java:289) | isSubscribed (PipedAuthApi.kt:37) | P1 |
| GET /feed | FeedHandlers.feedResponse() (ServerLauncher.java:296) | getFeed (PipedAuthApi.kt:34) | P1 |
| POST /import | FeedHandlers.importResponse() (ServerLauncher.java:336) | importSubscriptions (PipedAuthApi.kt:55) | P1 |
| POST /import/playlist | AuthPlaylistHandlers.importPlaylistResponse() (ServerLauncher.java:345) | clonePlaylist (PipedAuthApi.kt:61) | P1 |
| GET /subscriptions | FeedHandlers.subscriptionsResponse() (ServerLauncher.java:353) | subscriptions (PipedAuthApi.kt:42) | P1 |
| GET /playlists/:playlistId | PlaylistHandlers.playlistResponse() (ServerLauncher.java:173) | getPlaylist (PipedAuthApi.kt:99) | P1 |
| GET /streams/:videoId | StreamHandlers.streamsResponse() (ServerLauncher.java:111) | — | P2 |
| GET /clips/:clipId | StreamHandlers.resolveClipId() (ServerLauncher.java:118) | — | P2 |
| GET /channel/:channelId | ChannelHandlers.channelResponse() (ServerLauncher.java:125) | — | P2 |
| GET /c/:name | ChannelHandlers.channelResponse() (ServerLauncher.java:133) | — | P2 | [done 7a]
| GET /user/:name | ChannelHandlers.channelResponse() (ServerLauncher.java:140) | — | P2 |
| GET /@/:handle | ChannelHandlers.channelResponse() (ServerLauncher.java:148) | — | P2 |
| GET /nextpage/channel/:channelId | ChannelHandlers.channelPageResponse() (ServerLauncher.java:156) | — | P2 |
| GET /channels/tabs | ChannelHandlers.channelTabResponse() (ServerLauncher.java:163) | — | P2 |
| GET /nextpage/playlists/:playlistId | PlaylistHandlers.playlistPageResponse() (ServerLauncher.java:182) | — | P2 |
| GET /rss/playlists/:playlistId | PlaylistHandlers.playlistRSSResponse() (ServerLauncher.java:191) | — | P2 |
| GET /suggestions | SearchHandlers.suggestionsResponse() (ServerLauncher.java:200) | — | P2 |
| GET /opensearch/suggestions | SearchHandlers.opensearchSuggestionsResponse() (ServerLauncher.java:207) | — | P2 | [done 7a]
| GET /search | SearchHandlers.searchResponse() (ServerLauncher.java:215) | — | P2 |
| GET /nextpage/search | SearchHandlers.searchPageResponse() (ServerLauncher.java:222) | — | P2 |
| GET /trending | TrendingHandlers.trendingResponse() (ServerLauncher.java:231) | — | P2 | [done 3.11b]
| GET /comments/:videoId | StreamHandlers.commentsResponse() (ServerLauncher.java:238) | — | P2 |
| GET /nextpage/comments/:videoId | StreamHandlers.commentsPageResponse() (ServerLauncher.java:245) | — | P2 |
| GET /feed/rss | FeedHandlers.feedResponseRSS() (ServerLauncher.java:303) | — | P2 |
| GET /feed/unauthenticated | FeedHandlers.unauthenticatedFeedResponse() (ServerLauncher.java:311) | — | P2 |
| POST /feed/unauthenticated | FeedHandlers.unauthenticatedFeedResponse() (ServerLauncher.java:319) | — | P2 |
| GET /feed/unauthenticated/rss | FeedHandlers.unauthenticatedFeedResponseRSS() (ServerLauncher.java:327) | — | P2 |
| GET /subscriptions/unauthenticated | FeedHandlers.unauthenticatedSubscriptionsResponse() (ServerLauncher.java:360) | — | P2 |
| POST /subscriptions/unauthenticated | FeedHandlers.unauthenticatedSubscriptionsResponse() (ServerLauncher.java:368) | — | P2 |
| GET /registered/badge | GenericHandlers.registeredBadgeRedirect() (ServerLauncher.java:456) | — | P2 | [done 7a]
| POST /logout | UserHandlers.logoutResponse() (ServerLauncher.java:472) | — | P2 |
| GET /sponsors/:videoId | SponsorBlockUtils.getSponsors() (ServerLauncher.java:85) | — | P2 | [done 3.11b]
| GET /dearrow | SponsorBlockUtils.getDeArrowedInfo() (ServerLauncher.java:94) | — | P2 | [done 3.11b]
| GET /healthcheck | inline lambda (ServerLauncher.java:49) | — | P2 |
| GET /config | GenericHandlers.configResponse() (ServerLauncher.java:55) | — | P2 |
| GET /version | inline (ServerLauncher.java:62) | — | P2 |
| OPTIONS /* | inline (ServerLauncher.java:63) | — | P2 | [done 7a]
| GET /webhooks/pubsub | PubSubHelper.updatePubSub() (ServerLauncher.java:64) | — | P2 |
| POST /webhooks/pubsub | PubSubHandlers.handlePubSub() (ServerLauncher.java:75) | — | P2 |
| GET /storage/stat | StorageHandlers.statFile() (ServerLauncher.java:478) | — | P2 |
| POST /storage/put | StorageHandlers.putFile() (ServerLauncher.java:485) | — | P2 |
| GET /storage/get | StorageHandlers.getFile() (ServerLauncher.java:496) | — | P2 |
| GET / | redirect (ServerLauncher.java:504) | — | P2 |

Counts: P1 = 18, P2 = 33 (51 Piped routes total).

Key finding: current LibreTube (master) does NOT call any unauthenticated Piped routes — all media (streams, channel, search, suggestions, playlists, trending, comments) is fetched locally via NewPipe: `MediaServiceRepository.instance` is hard-coded to `NewPipeMediaServiceRepository` (api/MediaServiceRepository.kt:47, class NewPipeMediaServiceRepository.kt:256). Only the authenticated surface (login/feed/subscriptions/playlists) still goes to a Piped instance. So P1 routes all land in phase 4, and the phase 3 order (streams → channels → search → playlists → comments → trending) builds no P2-before-P1 conflict; phase list left as is.

EXTERNAL calls (LibreTube → non-Piped hosts, not our routes):
- SponsorBlock (https://sponsor.ajay.app, api/ExternalApi.kt): POST /api/skipSegments (:33), GET /api/skipSegments/{videoId} (:45), GET /api/videoLabels/{videoId} (:52), POST /api/branding (:57), POST /api/voteOnSponsorTime (:68), GET /api/branding/{videoId} (:71).
- ReturnYouTubeDislike (https://ryd-proxy.kavin.rocks, ExternalApi.kt:20-30): GET /votes.
- GitHub (api.github.com, ExternalApi.kt:19-27): latest release check.
- LibreTube Sync Server (sync.libretube.dev, api/ltsync/LibreTubeSyncServerApi.kt:32-141): 34 v1/* calls (account, playlists, subscriptions, groups, watch history, bookmarks).
- BotGuard (dynamic URL, ExternalApi.kt:74-83): POST botguardRequest.

# Inventory: image-proxy helpers (3.12b)

Private image-proxy URL helpers in crates/api route modules (bodies verified byte-identical with diff):
- channel.rs:156 proxy_channel (Channel, &str, Option<&str>) -> Channel — unique
- channel.rs:166 proxy_image (Option<String>, &str, Option<&str>) -> Option<String> — byte-identical to playlist.rs:102
- channel.rs:176 proxy_page (StreamsPage, ...) -> StreamsPage — byte-identical to playlist.rs:112
- channel.rs:183 proxy_tab_page (ChannelTabPage, ...) -> ChannelTabPage — unique
- channel.rs:194 proxy_items (Vec<ContentItem>, ...) -> Vec<ContentItem> — byte-identical to playlist.rs:119
- playlist.rs:91 proxy_playlist (Playlist, ...) -> Playlist — unique
- comments.rs:68 proxy_page (CommentsPage, ...) -> CommentsPage — distinct behaviour from the StreamsPage proxy_page (different type, different field)
- comments.rs:79 proxy_comment (Comment, ...) -> Comment — unique
- comments.rs:87 proxy_image (&str, ...) -> String — distinct from the Option version (different signature, different fallback expression)
- search.rs:110 proxy_result (SearchResult, ...) -> SearchResult — unique (wraps stream_urls::proxy_content_item)
Untouched: stream_urls/mod.rs pub proxy_streams / proxy_content_item (already shared, single home) and the dearrow.rs inline `rewrite` closure (in-handler, not a private fn).
→ proxy_images.rs gets 10 pub(crate) fns, one per distinct behaviour; name clashes resolved as proxy_streams_page / proxy_comments_page / proxy_image_str (bodies unchanged apart from the fn name and the one internal call inside proxy_comment).

# Inventory: LibreTube

- Proxy URL shape: LibreTube only ever *unwraps* backend-provided proxied URLs: `ProxyHelper.unwrapUrl` (helpers/ProxyHelper.kt:11-26) reads the `host` query parameter, sets the URL host to it and drops `host` + `qhash` params; URLs without `host` are left as-is. So a proxied URL we produce looks like `https://{orig-host}{path}?{query}&host={orig-host}&qhash={h}` — exactly what our proxy routes emit. Usage sites: StreamItem.kt:41,44,71-72; Playlist.kt:24,26.
- `/config` fields read: `donationUrl`, `statusPageUrl`, `imageProxyUrl` (api/obj/PipedConfig.kt:6-9). Note: no live call site for `/config` was found in current master (object only).
- Local extraction: yes, and it is the only media source. `MediaServiceRepository.instance` = `NewPipeMediaServiceRepository` (api/MediaServiceRepository.kt:47; NewPipeMediaServiceRepository.kt:256) built on NewPipeExtractor (helpers/NewPipeExtractorInstance.kt). No `c=WEB` or `ump` usage found anywhere (UNVERIFIED which NewPipe extraction client; no evidence of WEB-client stream URLs). Stream URLs never go through the proxy — only thumbnails/avatars inside Piped responses are unwrapped (ProxyHelper usage above).
- Playback: Media3 ExoPlayer (services/OnlinePlayerService.kt:14,17): DASH manifest generated by LibreTube itself as a base64 `data:` URI (helpers/PlayerHelper.kt:105-116 via DashHelper.createManifest; OnlinePlayerService.kt:293-298); HLS via HlsMediaSource (OnlinePlayerService.kt:14,303); SABR via SabrMediaSource (OnlinePlayerService.kt:226, player/SabrMediaSource.kt:31); live streams use the upstream `streams.dash` manifest directly (OnlinePlayerService.kt:288-293).
- No WEB/UMP GET path needed by LibreTube (no `c=WEB`/`ump` usage in repo; stream URLs come from local NewPipe extraction, not proxied).

# Inventory: DB

7 entities, 34 column rows (JPA, `reference/Piped-Backend/src/main/java/me/kavin/piped/utils/obj/db/`):

| entity | table | column | java type | constraints/relations |
|--------|-------|--------|-----------|----------------------|
| User | users | id | long | @Id, @GeneratedValue(IDENTITY) |
| User | users | username | String | unique, length=24, index username_idx |
| User | users | password | String | text |
| User | users | session_id | String | length=36, index users_session_id_idx |
| User | users_subscribed (ElementCollection) | channel | String | length=30, not null, index on subscriber+channel |
| User | (OneToMany playlists) | — | Set\<Playlist\> | mappedBy=owner, cascade=ALL |
| Playlist | playlists | id | long | @Id, IDENTITY |
| Playlist | playlists | playlist_id | UUID | unique, not null, UUID generator, index |
| Playlist | playlists | name | String | length=200 |
| Playlist | playlists | short_description | String | length=100 |
| Playlist | playlists | thumbnail | String | length=300 |
| Playlist | playlists | owner | User | @ManyToOne LAZY, FK, not null, index |
| Playlist | playlists_videos_ids (collection table) | videos | List\<PlaylistVideo\> | @ManyToMany, @OrderColumn videos_order |
| PlaylistVideo | playlist_videos | id | String | @Id, unique, length=16, not null, index |
| PlaylistVideo | playlist_videos | title | String | length=120 |
| PlaylistVideo | playlist_videos | duration | long | |
| PlaylistVideo | playlist_videos | thumbnail | String | length=400 |
| PlaylistVideo | playlist_videos | uploader_id | Channel | @ManyToOne LAZY, FK, not null, index |
| Channel | channels | uploader_id | String | @Id, unique, length=30, not null, index |
| Channel | channels | uploader | String | length=100 |
| Channel | channels | uploader_avatar | String | length=150 |
| Channel | channels | verified | boolean | |
| PubSub | pubsub | id | String | @Id, unique, length=24, index |
| PubSub | pubsub | subbed_at | long | index |
| Video | videos | id | String | @Id, unique, length=16, not null, index |
| Video | videos | title | String | length=120 |
| Video | videos | views | long | |
| Video | videos | duration | long | |
| Video | videos | uploaded | long | index video_uploaded_idx |
| Video | videos | thumbnail | String | length=400 |
| Video | videos | is_short | boolean | not null, default false |
| Video | videos | uploader_id | Channel | @ManyToOne LAZY, FK, not null, index |
| UnauthenticatedSubscription | unauthenticated_subscriptions | id | String | @Id, unique, length=24, not null, index |
| UnauthenticatedSubscription | unauthenticated_subscriptions | subscribed_at | long | not null, index |

Schema creation: `hibernate.hbm2ddl.auto=validate` (`reference/Piped-Backend/src/main/resources/hibernate.cfg.xml:7`) — schema comes from Liquibase: `changelog/db.changelog-master.xml` → `version/0-init.xml` (per-dialect SQL incl. `0-1-init-pg.sql`), `1-fix-subs.xml`, `2-fix-playlist-reordering-in-postgresql.xml`.

# Inventory: config & jobs

Config keys (37, from `config.properties` template + code; the 4 S3 keys share one row):

| key | default | purpose |
|-----|---------|---------|
| PORT | 8080 | server port |
| HTTP_WORKERS | 2 | HTTP worker threads |
| PROXY_PART | https://pipedproxy-cdg.kavin.rocks | proxy server URL |
| IMAGE_PROXY_PART | =PROXY_PART | image proxy URL |
| PROXY_HASH_SECRET | — | secret for hash-based proxy auth |
| CAPTCHA_BASE_URL | https://api.capmonster.cloud/ | captcha solver URL |
| CAPTCHA_API_KEY | — (required) | captcha API key |
| API_URL | https://pipedapi.kavin.rocks | public API URL |
| FRONTEND_URL | https://piped.video | frontend URL |
| COMPROMISED_PASSWORD_CHECK | true | haveibeenpwned check |
| DISABLE_REGISTRATION | false | disable registration |
| FEED_RETENTION | 30 | feed cleanup days |
| DISABLE_TIMERS | false | disable expensive timers |
| DISABLE_PUBSUB | false | disable YouTube pubsub sync |
| FEED_REFRESH | false | auto feed refresh thread |
| FEED_REFRESH_MINUTES | 15 | refresh interval |
| RYD_PROXY_URL | https://ryd-proxy.kavin.rocks | RYD proxy URL |
| SPONSORBLOCK_SERVERS | sponsor.ajay.app, sponsorblock.kavin.rocks | SponsorBlock servers |
| DISABLE_RYD | false | disable RYD |
| DISABLE_SERVER | false | timer-only mode |
| DISABLE_LBRY | false | disable LBRY streams |
| SUBSCRIPTIONS_EXPIRY | 30 | unauth subscription expiry days |
| CONSENT_COOKIE | true | consent cookie for geo content |
| SENTRY_DSN | — | error tracking |
| S3_ENDPOINT / S3_ACCESS_KEY / S3_SECRET_KEY / S3_BUCKET | — | S3 storage |
| MATRIX_SERVER | https://matrix-client.matrix.org | matrix server |
| MATRIX_TOKEN | — | matrix access token |
| GEO_RESTRICTION_CHECKER_URL | — | geo restriction checker |
| BG_HELPER_URL | — | BG helper for PoTokens |
| hibernate.connection.url | jdbc:postgresql://postgres:5432/piped | DB URL |
| hibernate.connection.driver_class | org.postgresql.Driver | JDBC driver |
| hibernate.dialect | PostgreSQLDialect | dialect |
| hibernate.connection.username | piped | DB user |
| hibernate.connection.password | changeme | DB password |

Features / background jobs (12):

| feature/job | file:line | what it does |
|-------------|-----------|--------------|
| RSS feeds | handlers/auth/FeedHandlers.java:197-220 | RSS feeds for playlists/channels |
| endpoint executor | server/ServerLauncher.java:41-50 | cached executor for async endpoints |
| pubsub subscribe | server/ServerLauncher.java:64-68 | GET /webhooks/pubsub |
| pubsub callback | server/ServerLauncher.java:75-79 | POST /webhooks/pubsub |
| SponsorBlock/dearrow | server/ServerLauncher.java:85-100 | /sponsors/:videoId, /dearrow |
| matrix sync | Main.java:90-94 | virtual thread, matrix federation sync |
| player cache cleanup | Main.java:96-102 | clears YouTube player cache every 60 min |
| pubsub refresh | Main.java:126-177 | refreshes expired YouTube subscriptions ~90 min |
| old video cleanup | Main.java:213-235 | deletes videos older than FEED_RETENTION, 60 min |
| orphan playlist cleanup | Main.java:237-259 | removes playlist videos not in any playlist, 60 min |
| feed refresh | Main.java:261-300 | polls subscribed channels for new videos |
| PoToken provider | utils/BgPoTokenProvider.java:21,51 | scheduled refresh of YouTube PoTokens |

## Import/export

The old backend has import only — no CSV/OPML/Google Takeout/video-history export endpoints exist (searched `csv|opml|takeout|export`).

| file:line | endpoint or function | input format | what it does |
|-----------|----------------------|--------------|--------------|
| server/ServerLauncher.java:336-341 | POST /import | JSON array of channel IDs (`String[]`); optional `override` query param | merge or replace user subscriptions, save unknown channels; async, `AcceptedResponse` |
| server/ServerLauncher.java:345-350 | POST /import/playlist | JSON `{"playlistId": "..."}` | fetches playlist via NewPipe `PlaylistInfo.getInfo()` (with pagination), saves channels + playlist with videos; async |
| handlers/auth/FeedHandlers.java:286-310 | `importResponse(session, channelIds, override)` | (implements /import) | session check, load user, merge/replace subscriptions, async commit |
| handlers/auth/AuthPlaylistHandlers.java:391-465 | `importPlaylistResponse(session, playlistId)` | (implements /import/playlist) | NewPipe playlist fetch, channel + playlist persistence, async |

Frontend has an ImportPage.vue (route /import); phase 4.7 adds the export side (Google Takeout, NewPipe, Piped formats) that the old backend lacks.

# Inventory: proxy

piped-proxy request flow (10 lines, `reference/piped-proxy/src/`):

1. `finalize_url()` filters out `qhash`, `range`, `rewrite` from the query map and re-appends `qhash` if present (utils.rs:13-54).
2. `localize_url(url, host)` extracts the host, inserts a `host` param, calls `finalize_url()` (utils.rs:57-81).
3. CORS on every response: `Access-Control-Allow-Origin/-Headers/-Methods: *` (main.rs:148-150).
4. Header policy (deny-list, main.rs:154-177): never forwarded either way: `access-control*`, host, content-length, set-cookie, alt-svc, accept-ch, report-to, strict-transport-security, user-agent, range, transfer-encoding, x-real-ip, origin, referer, x-title. Our proxy uses an allow-list instead (2.1).
5. `qhash` query param is required and must be exactly 8 chars (main.rs:298-303).
6. `host` query param is required (main.rs:358-363).
7. Target domain is validated against `ALLOWED_DOMAINS` (main.rs:377-378; list at main.rs:135: youtube.com, googlevideo.com, ytimg.com, ggpht.com, googleusercontent.com, lbryplayer.xyz, odycdn.com, ajay.app).
8. `ump` query param marks UMP-format streams (main.rs:402).
9. Allowed request headers are forwarded to upstream, allowed response headers forwarded back (main.rs:464-486).
10. `range` + upstream `content-length` trigger a 200→206 correction with Content-Range (main.rs:491-492); DASH/HLS manifest URLs and thumbnails are rewritten through `localize_url()` (main.rs:588-592).

Query params read: qhash (8-char), range, rewrite, ump, host, c (ANDROID/WEB), expire, mime, clen.

HTTP method handling (`reference/piped-proxy/src/main.rs`):

| file:line | HTTP method handled | request/response body |
|-----------|---------------------|-----------------------|
| main.rs:276-286 | client: OPTIONS, GET, HEAD only; any other method (incl. POST) → 405 MethodNotAllowed | client request body is never read |
| main.rs:381, 398 | — | `video_playback` = path `/videoplayback`; `is_web` = `c=WEB` query param |
| main.rs:447-453 | upstream: `Method::POST` when `is_web && video_playback`, else mirrors the client method | — |
| main.rs:457-459 | upstream POST (web videoplayback only) | request body replaced with fixed `Body::from("x\0")`; nothing streamed from the client |
| main.rs:659, 663 | response | streamed back via `response.streaming(resp.bytes_stream())` |

So: POST is NOT accepted from clients, but the proxy sends a fixed-body (`x\0`) POST upstream for web videoplayback; only the response body is streamed. Our proxy adds true client→upstream POST passthrough for SABR/UMP (phase 2.5).

Images (2.2.1): piped-proxy has no image path list; any path, host from `host`, domain allowlist (main.rs:358-360, :377-379; only /videoplayback special, :381). Ours: every path except /videoplayback goes to the image handler; host must be under ytimg.com, ggpht.com or googleusercontent.com. Backend URL shape: {IMAGE_PROXY_PART}/{path}?host={host} (+qhash if secret set), URLUtils.java:55-156. avif/webp transcoding: piped-proxy features `avif`/`webp` (Cargo.toml:42-48); later option, not planned.

Manifests (2.3): rewrite decided by upstream `content-type` (`application/x-mpegurl`/`vnd.apple.mpegurl` → HLS at main.rs:574-576, `video/vnd.mpeg.dash.mpd`/`application/dash+xml` → DASH at main.rs:599); HLS rewrites `URI="([^"]+)"` attrs (regex main.rs:99) then non-comment non-empty plain URL lines line-by-line via localize (main.rs:574-597); DASH rewrites `BaseURL>(https://[^<]+)</BaseURL` with XML-escape (main.rs:100-101, escape_xml utils.rs:77-93). Localized URL shape `/{path}?{query-in-order}&host={host}` (localize_url utils.rs:57-75). hls/dash manifest sources: extractor convert.rs:60-61 (`hls: player.hls_manifest_url`, `dash: player.dash_manifest_url`); backend shape Piped-Backend CollectionUtils.java:83-84 `rewriteVideoURL(getHlsUrl/getDashMpdUrl)`, URLUtils.java:51-53.

Checks (2.4):
- qhash: verification main.rs:292-360 (secret from `HASH_SECRET`; byte order: query pairs except `qhash`/`range`/`rewrite`, decoded (form_urlencoded / qstring), sorted (key,value) + deduplicated, each key-then-value, then request path truncated at `/range/` if present, then secret; first 8 hex of BLAKE3; missing/wrong → 400) and generation Piped-Backend URLUtils.java:121-131 (BLAKE3-256, same order, substring(0,8)); both agree. qstring parse: `QString::from(req.query_string())` main.rs:290 (crate source NOT IN REGISTRY, decode behavior taken from the two reference implementations). (our own rule; byte-compatibility with Piped-Backend is not a goal) Phase 3 URL signing must call proxy's query_hash, not reimplement it.
- expire: main.rs:384-396, `/videoplayback` only; `parse::<i64>()?` (garbage → 400); `now > expiry` → 400 "Expire time in past".
- rewrite: main.rs:365, `query.get("rewrite") != Some("false")` — off only for exactly `rewrite=false`; skips manifest rewriting, body returned unchanged.

POST (2.5): piped-proxy: client POST → 405 (main.rs:281-287); upstream POST only when `video_playback && c=WEB` (`is_web`, main.rs:398, 449-450) with a fixed `Body::from("x\0")` (main.rs:459); request headers forwarded by allow-list (main.rs:464-472); UMP responses are transformed by `UmpTransformStream` (ump_stream.rs:57) at main.rs:638. Ours: true client→upstream passthrough on `/videoplayback` and `/videoplayback/{*rest}` — client body streamed via `reqwest::Body::wrap_stream(body.into_data_stream())` (video_playback_post.rs), only `content-type`/`accept` request headers forwarded (allow-list), no UMP transform (the browser SABR adapter parses UMP itself); end-to-end SABR check deferred to phase 5 (needs rustypipe SABR fields).

# Inventory: frontend

19 routes (`reference/Piped/src/router/`):

| route path | view component | page |
|------------|----------------|------|
| / | Home | redirects to trending or feed |
| /trending | TrendingPage.vue | trending videos |
| /preferences | PreferencesPage.vue | user preferences |
| /results | SearchResults.vue | search results |
| /playlist | PlaylistPage.vue | single playlist |
| /:path(v\|w\|embed\|live\|shorts\|watch)/:v? | WatchVideo.vue | video player/watch |
| /watch_videos | WatchVideo.vue | watch page |
| /clip/:clipId | ClipsPage.vue | clip |
| /:path(channel\|user\|c)/:channelId/:videos? | ChannelPage.vue | channel page |
| /@:channelId | ChannelPage.vue | channel handle |
| /login | LoginPage.vue | login form |
| /register | RegisterPage.vue | registration form |
| /feed | FeedPage.vue | subscription feed |
| /import | ImportPage.vue | import subscriptions |
| /:videoId([a-zA-Z0-9_-]{11}) | VideoRedirect.vue | video redirect |
| /subscriptions | SubscriptionsPage.vue | subscriptions list |
| /history | HistoryPage.vue | watch history |
| /playlists | PlaylistsPage.vue | playlist list |
| /:pathMatch(.*)* | PageNotFound.vue | 404 |

42 preferences (localStorage via PreferenceManager; key | default | type | used by):

| key | default | type | used by |
|-----|---------|------|---------|
| searchHistory | false | bool | SearchResults, SearchSuggestions |
| homepage | "trending" | string | TrendingPage, NavBar, FeedPage |
| region | "US" | string | TrendingPage |
| hideWatched | false | bool | VideoItem, FeedPage |
| watchHistory | false | bool | VideoPlayer, WatchVideo, HistoryPage |
| autoDeleteWatchHistory | false | bool | HistoryPage |
| autoDeleteWatchHistoryDelayHours | "24" | string | HistoryPage |
| playerAutoPlay | true | bool | VideoPlayer |
| enabledCodecs | "vp9,avc" | string | VideoPlayer |
| subtitles | "" | string | VideoPlayer |
| hl | "en" | string | VideoPlayer, PreferencesPage |
| autoDisplayCaptions | false | bool | VideoPlayer |
| showMarkers | true | bool | VideoPlayer |
| listen | false | bool | VideoPlayer, WatchVideo |
| prefetchLimit | 2 | number | VideoPlayer |
| quality | 0 | number | VideoPlayer |
| bufferGoal | 10 | number | VideoPlayer |
| volume | auto | number | VideoPlayer |
| rate | 1 | number | VideoPlayer |
| preferHls | false | bool | VideoPlayer, WatchVideo |
| proxyLBRY | false | bool | VideoPlayer |
| autoPlayNextCountdown | 5 | number | WatchVideo |
| selectedSkip | "sponsor,interaction,selfpromo,music_offtopic" | string | WatchVideo |
| skipOptions | (JSON) | json | WatchVideo |
| minSegmentLength | 0 | number | WatchVideo |
| autoplay | 1 | number | WatchVideo |
| theaterMode | auto | bool | WatchVideo |
| minimizeComments | false | bool | WatchVideo |
| minimizeDescription | true | bool | WatchVideo |
| minimizeRecommendations | false | bool | WatchVideo |
| minimizeChapters | false | bool | WatchVideo |
| sponsorblock | true | bool | WatchVideo |
| shareWithTimeCode | true | bool | ShareModal |
| shareAsPipedLink | true | bool | ShareModal |
| shareWithPlaylist | true | bool | ShareModal |
| feedFilter | "all" | string | FeedPage |
| mobileChapterLayout | "Horizontal" | string | ChaptersBar |
| selectedPlaylist | dynamic | string | PlaylistAddModal |
| authToken | dynamic | string | Login, Register, Preferences |
| localSubscriptions | [] | json | useSubscriptions |
| customInstances | [] | json | useCustomInstances |

## Player

shaka-player 5.1.0 (`reference/Piped/package.json:23`); all player code in `reference/Piped/src/components/VideoPlayer.vue`:

| file:line | what the player code does there |
|-----------|---------------------------------|
| :81 | lazy `import("shaka-player/dist/shaka-player.ui.js")` (Shaka UI) |
| :122-126 | state: `shakaLib`, `playerInstance`, `uiInstance`, `shakaPromise` |
| :420 | registers custom overflow-menu element `open_new_tab` |
| :453-467 | `configure()`: preferred video/audio codecs, manifest options, `streaming.segmentPrefetchLimit`, `retryParameters` |
| :617-631 | DASH manifest: `props.video.dash`, or generated client-side via `DashUtils.generate_dash_file_from_formats()` as a base64 data URI |
| :623, :661 | `preferHls` preference selects HLS vs DASH |
| :662-665 | uris: DASH `application/dash+xml` / HLS `video/mp4` (`props.video.hls`) |
| :675 | `shakaLib.polyfill.installAll()` |
| :677-678 | `new shakaLib.Player()` + `attach(el)` |
| :685-707 | `getNetworkingEngine().registerRequestFilter()`: rewrites googlevideo.com / lbryplayer.xyz requests through the proxy, preserving Range |
| :709-710 | buffering: `bufferingGoal` from preference (default 10 s), `bufferBehind: 300` |

No `sabr` matches anywhere in `reference/Piped/src` — SABR is new to our player (DASH → SABR → HLS order per Decisions).

# Inventory: channel (rustypipe 0.11.4)
rustypipe 0.11.4 from the cargo registry (`~/.cargo/registry/src/*/rustypipe-0.11.4/`); file:line below are relative to that root. RustyPipeQuery methods, all in src/client/channel.rs:
- `pub async fn channel_videos<S: AsRef<str> + Debug>(&self, channel_id: S) -> Result<Channel<Paginator<VideoItem>>, Error>` — src/client/channel.rs:83
- `pub async fn channel_videos_order<S: AsRef<str> + Debug>(&self, channel_id: S, order: ChannelOrder) -> Result<Paginator<VideoItem>, Error>` — src/client/channel.rs:95
- `pub async fn channel_videos_tab<S: AsRef<str> + Debug>(&self, channel_id: S, tab: ChannelVideoTab) -> Result<Channel<Paginator<VideoItem>>, Error>` — src/client/channel.rs:106
- `pub async fn channel_videos_tab_order<S: AsRef<str> + Debug>(&self, channel_id: S, tab: ChannelVideoTab, order: ChannelOrder) -> Result<Paginator<VideoItem>, Error>` — src/client/channel.rs:119
- `pub async fn channel_search<S: AsRef<str> + Debug, S2: AsRef<str> + Debug>(&self, channel_id: S, query: S2) -> Result<Channel<Paginator<VideoItem>>, Error>` — src/client/channel.rs:135
- `pub async fn channel_playlists<S: AsRef<str> + Debug>(&self, channel_id: S) -> Result<Channel<Paginator<PlaylistItem>>, Error>` — src/client/channel.rs:151
- `pub async fn channel_info<S: AsRef<str> + Debug>(&self, channel_id: S) -> Result<ChannelInfo, Error>` — src/client/channel.rs:174
- `pub async fn resolve_url<S: AsRef<str> + Debug>(self, url: S, resolve_albums: bool) -> Result<UrlTarget, Error>` — src/client/url_resolver.rs:61
- `pub async fn resolve_string<S: AsRef<str> + Debug>(self, s: S, resolve_albums: bool) -> Result<UrlTarget, Error>` — src/client/url_resolver.rs:239 (resolves channel name, legacy user name or @handle to UrlTarget::Channel; resolve_albums UNVERIFIED)
- `pub enum ChannelVideoTab { Videos, Shorts, Live }` (derives UNVERIFIED) — src/param/mod.rs:17-24
- `#[non_exhaustive] pub struct Channel<T>` — src/model/mod.rs:800-826; derives Debug, Clone, Serialize, Deserialize, PartialEq, Eq (src/model/mod.rs:799); fields: id: String, name: String, handle: Option<String>, subscriber_count: Option<u64>, video_count: Option<u64>, avatar: Vec<Thumbnail>, verification: Verification, description: String, tags: Vec<String>, banner: Vec<Thumbnail>, has_shorts: bool, has_live: bool, visitor_data: Option<String>, content: T
- `#[non_exhaustive] pub struct ChannelInfo` — src/model/mod.rs:837-854 (derive line UNVERIFIED past 854); derives Debug, Clone, Serialize, Deserialize, PartialEq, Eq (src/model/mod.rs:836); fields: id: String, url: String, description: String, subscriber_count: Option<u64>, video_count: Option<u64>, create_date: Option<Date>, view_count: Option<u64>, country: Option<Country>, links: Vec<(String, String)>
- GET /channel/{id} and GET /user/{name}: Channel { id, name, avatarUrl, bannerUrl, description, nextpage, subscriberCount (i64), verified (bool), relatedStreams (first page of the Videos tab, content items), tabs: [ { name, data } ] } — tabs exclude Videos; data is an opaque string the client sends back.
- GET /nextpage/channel/{id}?nextpage= → { nextpage, relatedStreams } (more Videos-tab items); empty nextpage → 400 "nextpage is a required parameter".
- GET /channels/tabs?data=&nextpage= (nextpage optional) → { nextpage, content: [content items] }; empty data → 400 "data is a required parameter".
- Tab names LibreTube knows: shorts, livestreams, playlists, albums, podcasts, courses. Ours: whichever of shorts, livestreams, playlists rustypipe supports.
- Our tab `data` = serde_json of { channelId, tab } (our own format, opaque to clients).

# Inventory: comments (rustypipe 0.11.4)
Source: vendored rustypipe (vendor/rustypipe). APIs (all verified):
- `RustyPipeQuery::video_details(video_id) -> VideoDetails` — vendor/rustypipe/src/client/video_details.rs:34; `VideoDetails.top_comments: Paginator<Comment>` (:687), `visitor_data: Option<String>` (:693).
- `RustyPipeQuery::video_comments(ctoken, visitor_data: Option<&str>) -> Paginator<Comment>` — vendor/rustypipe/src/client/video_details.rs:57 (same call serves nextpage and replies).
- `Paginator { count: Option<u64>, ctoken: Option<String>, visitor_data, endpoint }` — vendor/rustypipe/src/model/paginator.rs:14.
- `Comment` — vendor/rustypipe/src/model/mod.rs:761; fields: id: String, text: RichText, author: Option<ChannelTag>, publish_date_txt: String, like_count: Option<u32>, reply_count: u32, replies: Paginator<Comment>, by_owner: bool, pinned: bool, hearted: bool. `ChannelTag` (:714): id, name, avatar: Vec<Thumbnail>, verification: Verification. `Verification::verified()` (:753). `RichText` → HTML via `rustypipe::model::richtext::ToHtml`.
Model (crates/model/src/comments.rs, serde camelCase):
- `Comment { author: String, thumbnail: String, comment_id: String, comment_text: Option<String>, commented_time: String, commentor_url: String, replies_page: Option<String>, like_count: i64, reply_count: i64, hearted: bool, pinned: bool, verified: bool, creator_replied: bool, channel_owner: bool }`.
- `CommentsPage { comments: Vec<Comment>, nextpage: Option<String>, disabled: bool, comment_count: i64 }`.
- JSON keys (LibreTube/Piped): comments, nextpage, disabled, commentCount.
- LibreTube requires non-null (must serialize, empty string not null): author, commentId, commentedTime, commentorUrl, hearted, likeCount, pinned, thumbnail, verified, replyCount.
Extractor trait: `comments(&self, video_id: &VideoId) -> CommentsPage`, `comments_next(&self, video_id: &VideoId, nextpage: &str) -> CommentsPage`; all 6 implementors (stubs return NotFound).
RustyPipe mapping (comments_convert):
- comments: `video_details` → `top_comments`; ctoken None → `CommentsPage { comments: [], nextpage: None, disabled: true, comment_count: 0 }`; else `video_comments(ctoken, visitor_data)`, commentCount = count as i64 else -1.
- comments_next: `decode_next` → `video_comments(ctoken, None)`, commentCount = -1, disabled = false.
- Per-comment: author = author.name or ""; thumbnail = best_thumbnail(avatars) or ""; commentId = id; commentText = text.to_html() (None if empty); commentedTime = publish_date_txt; commentorUrl = "/channel/{author.id}" or ""; repliesPage = replies.ctoken via encode_next (None if no ctoken); likeCount = like_count or 0; replyCount = reply_count; hearted, pinned; verified = author.verification.verified(); channelOwner = by_owner; creatorReplied = false (rustypipe has no field — hardcode).
- Replies use the same comments_next route; repliesPage is another nextpage token.
Cache: comments + comments_next fresh 10 min, stale 24h; first-page key = VideoId, next key = ChannelNextKey (id + nextpage, doc comment updated).
cache_layer.rs (288 lines) exceeds 300 once comments land → split per "Split method" (per-method impl blocks by topic into sibling files) before adding comments.

# Decisions (2026-11-04)

## Extended API (on top of the Piped-compatible API)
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

## YouTube politeness
- Extractor decorators: Cached(RateLimited(RustyPipe)), same trait. moka in memory (TTL + size + request coalescing), governor for outbound rate (steady rate + burst + concurrency cap); separate looser limit for media bytes.
- TTLs: streams until link expire minus a margin (~5h of ~6h); video details hours-days; channel 15-60 min; playlists 30 min+; search and comments 5-15 min; suggestions and trending 1 h; not-found/unavailable a few minutes; images long Cache-Control. Cache keys include language/region if those are added.
- On 429 / bot-check / login-required: exponential backoff, short circuit breaker, serve stale cache (stale-if-error).
- One stable client identity: one shared HTTP client (HTTP/2, connection reuse), rustypipe storage in data_dir, no user-agent rotation.
- Inbound: per-IP limits in a [limits] config section, strictest on search; optional concurrent-stream cap per IP in the proxy.
- Phase 4: durable metadata cache in Postgres; subscription feed via channel RSS (/feeds/videos.xml?channel_id=) for subscribed channels only, with jitter and activity-based cadence. 4c-4a added the `channel_feed_state` and `feed_items` tables (jsonb payload, bigint millisecond epochs) plus the per-channel refresh-state functions (list/ensure/claim/finish/delete); the refresher follows. 4c-4b added the stored-feed-item functions: upsert with per-channel trim to 50, latest items per channel, and the 30-day retention delete. 4c-4c added the RSS channel-feed module (feed_rss.rs): a roxmltree-based parser for the YouTube Atom feed (valid video ids only, capped at 100 entries) plus a bounded reqwest fetcher (30 s timeout, 2 MiB body cap) with local-listener tests. 4c-4d-1 added refresh_channel (feed_refresh.rs): the Atom RSS feed is only a change detector, the extractor's channel page is fetched at most once when the RSS surfaces an id the channel has not stored, and its videos are stored as JSON feed rows newest-first (cap 200). 4c-4d-2a added an `Extractor` impl for `Arc<E>` so one extractor instance can be shared between the app and background tasks. 4c-4d-2 added the background feed refresher (feed_refresh_loop.rs): a detached loop ticking every 60 s, one refresh cycle per tick claiming up to 50 due channels and refreshing at most 4 concurrently with a per-channel timeout, plus a maintenance pass (ensure feed state for subscribed channels, delete unsubscribed state, 30-day retention prune) on every 10th tick, started from main.rs only when a database is configured. 4c-4e-1 added `recently_refreshed_channel_ids` in feed_store.rs (the stored feed is trusted only for channels refreshed recently). 4c-4e-2 added the stored read path (feed_stored.rs in the api crate): the authenticated /feed and /feed/rss serve the stored items of channels refreshed within 24 h and take the unchanged live path for the rest, with the complete live feed on any database error; unauthenticated feeds and no-database instances are unchanged. 4d-2 login rate limiting (as built): an in-memory limiter (login_limit.rs) counts failures per account name (10 / 15 min, case-insensitive) and per public client address (100; register 20 per address), answering 429 with a Retry-After before any lookup or hashing; success clears the name counter, accounts-disabled stays 404 first, unknown accounts fail like wrong passwords, private and unknown peers are not address-limited, and the map is bounded (10 000 keys, oldest window evicted).
  - 4c-3a: added the metadata_cache table (service, kind, cache_key, payload jsonb, fetched_at) for streams, channels, channels-by-name and playlists; wiring follows in 4c-3b.
  - 4c-3b: wired the optional Postgres L2 behind CachedExtractor for stream/channel/channel_by_name/playlist: fresh row served on L1 miss, stale row (up to 7 days) on Upstream/Throttled, db failures never fail or slow a request.
  - 4c-3c: prunes metadata_cache rows older than 7 days at startup and every 6 hours when a database is configured.

## Server and deployment
- Unix socket listen, nginx example (unix socket, upstream keepalive, proxy_buffering off), reqwest HTTP/2 on by default.
- Phase 7: optional native TLS + HTTP/2, then optional HTTP/3 (quinn/h3) behind a cargo feature.

## Phase 4 additions
- [done] A `service` column (youtube now, twitch later) on subscriptions, caches and history from the start.
- Encrypted per-user token storage (Twitch chat token, Twitch session token).

## Player and site features (phase 5)
- Player: chapters on the seek bar, storyboard hover previews, SponsorBlock auto-skip per category + DeArrow titles, loudness normalization (if rustypipe exposes loudness), auto-translated subtitles, audio-only mode, resume / mark watched / hide watched, picture-in-picture, speed, keyboard shortcuts, sleep timer.
- Site: YouTube-style URLs on our domain (/watch?v=, /shorts/{id}, /@handle, /channel/{id}, /playlist?list=) so redirect extensions work; clickable timestamps and links in descriptions and comments; audio download (no video muxing at first); subscriptions RSS /feed/rss; import/export in Piped, NewPipe and FreeTube formats; installable PWA.
- YouTube live chat READ-ONLY: one shared server-side poller per live stream (live_chat/get_live_chat at YouTube's requested interval), chat replay for past streams, emojis proxied, super chats / memberships / polls shown read-only. No sending on YouTube.

## Phase 7: Twitch (extended API and our web UI only)
- Own extractor (GQL playback access token -> HLS for live and VODs; streamlink's Twitch plugin as reference); proxy host entries (ttvnw.net, jtvnw.net); live status in one combined YouTube + Twitch subscription feed.
- Chat relay through our server: anonymous read-only; logged-in sending via the OAuth device-code flow (admin registers a client id; chat-only scopes).
- Chat features: Twitch emotes (proxied), sending emotes, badges, sub/gift/raid notices, BTTV/FFZ/7TV emote relays. Maybe: read-only polls/predictions (internal API, brittle). Not possible: voting, channel points.
- Ad-free subscriber viewing: a SEPARATE opt-in "Twitch session token" (the twitch.tv auth-token cookie, as streamlink uses), stored encrypted, with a UI warning: unofficial, may break, full account access, trusted instance only. Playback tokens of logged-in users are cached per user, never shared.
- Clips, VODs with chat replay, low-latency toggle, theater mode. No ad filtering.
- Later optional: mod actions (owner decision 2026-11-04). (restored by plan audit)

## Fork session (LibreTube-AI, after the rewrite)
- Revert e7812c76b ("remove support for using Piped") and abd907390 ("remove Piped proxy URL rewriting"); resolve the 3 conflicts (PreferenceHelper.kt, DataManagementSettings.kt, account_settings.xml); Piped vs NewPipe as a setting; the proxy rewrite must keep the proxy URL's path prefix (/proxy). Later: use the extended API (relays, sync, DASH, recommendations).

## Known issues
- FIXED in 3.8p (vendored rustypipe patch, `vendor/rustypipe/PATCHES.md`): `playlist()` failed on ALL playlists with `InvalidData("itemSectionRenderer empty")` — now fixed by a fallback continuation request; channel playlists tab returned 0 items — fixed by the tab-rename patch; both sets of tests un-parked and passing live (regular playlist test data changed to PLbZIPy20-1pN7mqjckepWF78ndb6ci_qi, which has >= 101 items so a next page exists).

## Phase 4 account routes
- 4.3b routes (Piped-compatible): POST /register {username,password} -> {"token"}; POST /login same body -> {"token"}; POST /logout (token in Authorization header) -> {"message":"ok"}; POST /user/delete {password} + token -> {"username"}.
- Token travels raw in the `Authorization` header; a leading "Bearer " prefix (case-insensitive) is also accepted; empty is rejected.
- Usernames lowercased on register and login; db unique index is case-insensitive anyway.
- Account routes and all later /user/* (authenticated user data) routes answer `{"error": "<text>", "message": "<text>"}` (same text in both fields) because LibreTube displays the `error` field; other routes keep the {"error": kind, "message": text} shape. The exact account-route texts: 400 "This instance has registrations disabled."; 400 "The username you have used is already taken."; 400 "Invalid request sent." (missing/blank field or invalid JSON) or the crates/auth validation message; 401 "The username or password you have entered is incorrect." (login failure, wrong password on delete); 401 "An invalid Session ID was provided." (missing/unknown/expired token); 404 "Accounts are not enabled on this instance." on all four routes when no database is configured.
- Login for an unknown user still runs auth::dummy_verify; all argon2 work runs in tokio::task::spawn_blocking.
- Account routes get no Cache-Control: the middleware only sets it on known public 2xx paths.
- Tests: token_from_headers unit tests in crates/api/src/accounts_tests.rs; HTTP tests in crates/server/tests/accounts_routes.rs through the existing server::app::app_with_database (config-derived accounts settings + `Option<db::Db>`); ignored db tests use TestDb (`.agent-db-url`).
- First-account bootstrap is 4.3c, not this step.

## Phase 4 first account
- The first account is created on the host with `rustpiped create-user <username> [--admin]`; the password is read from stdin (one line, trailing newline stripped) and is never accepted as an argument or env var.
- It uses the same validation as /register (auth::validate_username/validate_password, error strings as is), lowercases the username, hashes with argon2id in spawn_blocking, and checks duplicates via db::create_user (UsernameTaken -> "username already taken"). It requires `[db] database_url` in the config; otherwise a short message and exit 1.
- The subcommand does not start the server and never logs or prints the password, hash or a connection URL; the only stdout is `created user <name>`.
- clap is already a workspace dependency (used by the binary), so cli::parse_args is built on clap::Command::try_get_matches_from over &[String] (pure, testable; the Err is the usage string). `--config` stays a global flag and works with the subcommand in either position.
- The password is echoed when typed into a terminal (no echo-suppression dependency); piping (`printf '%s\n' "$PW" | rustpiped create-user alice --admin`) is the recommended way.

## Phase 4 subscriptions
- Table `subscriptions(user_id uuid references users on delete cascade, service text not null default 'youtube', channel_id text not null, name text, avatar_url text, verified boolean not null default false, created_at timestamptz not null default now(), primary key (user_id, service, channel_id))` + index on (user_id, service).
- Routes: POST /subscribe and /unsubscribe (body {"channelId": ...}, idempotent, 400 on missing/invalid id), GET /subscribed?channelId= ({"subscribed": bool}), GET /subscriptions, POST /import?override=true|false (JSON array, override deletes existing first, invalid ids skipped, max 10000), GET+POST /subscriptions/unauthenticated (no account, same item shape, max 500). Auth routes use the existing raw-token Authorization header (401 invalid session, 404 when the db is disabled); all auth routes answer 404 "Accounts are not enabled on this instance." without a db.
- Item shape {"url": "/channel/<id>", "name", "avatar" or null, "verified"}; list sorted by name case-insensitively, stable.
- Lazy metadata snapshot: rows with a NULL name are resolved through the cached channel fetch (concurrency 4, 3 s timeout each); success is persisted to the row; a failed fetch only affects that one response (name = channel id, verified false) and is retried on the next call. /subscribe does not fetch; /import stores ids only; the unauthenticated variant uses the same resolver without persistence.
- Channel id validation is a pure function: 24 chars, starts "UC", then [A-Za-z0-9_-]; reused by both subscribe and import paths.

# Phase 4 feed (4a-2)

- Feed is generated on demand per request: each subscribed channel's uploads are fetched through the extractor (first page of the channel's Videos tab) and cached per channel in a moka future cache held in ApiState (key = channel id, TTL 15 min, max 5000); failures are skipped per channel, all failed → 200 `[]`.
- Fetching: per-channel timeout 4 s, concurrency 6, single-flight coalescing via the cache's `try_get_with`; durable per-channel refresh is deferred to 4c.
- Routes: GET /feed?authToken= (Authorization header fallback), GET /feed/rss?authToken=&filter=, GET+POST /feed/unauthenticated (?channels= comma list or JSON array body; max 500 ids, invalid skipped), GET /feed/unauthenticated/rss?channels=&filter=; filter "videos" (not shorts) / "shorts" (only) / anything else = all; JSON caps at 500 items, RSS at the newest 100.
- Items reuse the model StreamItem with thumbnails/avatars proxy-rewritten like other lists; Cache-Control private (auth) / public, s-maxage=120 (unauth); RSS is hand-built Atom (application/atom+xml) with a pure XML escaping function.

## Phase 4 playlists (4a-3)
- Storage: `playlists(id uuid pk default gen_random_uuid(), user_id references users on delete cascade, service default 'youtube', name, description default '', created_at, updated_at)` + `playlist_videos(playlist_id references playlists on delete cascade, position integer, video_id, title, uploader_name, uploader_url, thumbnail_url, duration bigint, added_at, pk (playlist_id, position))`; positions are dense — remove/clear delete + renumber in one transaction.
- Routes (auth via the raw-token Authorization header; 404 "Accounts are not enabled on this instance." without a db, 401 invalid session when unauthenticated with a db): GET /user/playlists → items {"id","name","shortDescription","thumbnail" (skipped when null),"videos"} in creation order; POST /user/playlists/create {"name"} (trimmed 1..=100 else 400) → {"playlistId"}; POST /user/playlists/rename, delete, clear → {"message":"ok"}; PATCH /user/playlists/description (max 1000 chars); POST /user/playlists/add {"playlistId","videoId"} or {"playlistId","videoIds":[...]} (valid 11-char ids, duplicates allowed, max 5000 → 400); POST /user/playlists/remove {"playlistId","index"} 0-based, missing/out-of-range → 400. Foreign or missing playlists answer an identical 404 "Playlist not found." so other users' ids are never revealed.
- Public branch: GET /playlists/{id} when the id parses as a UUID → stored playlist {"name","thumbnailUrl","description","bannerUrl":null,"nextpage":null,"uploader": owner username,"uploaderUrl":null,"uploaderAvatar":null,"videos": count,"relatedStreams":[stream items]}, unauthenticated; non-UUID ids keep the extractor path; /nextpage/playlists/{uuid} → empty page {nextpage:null, relatedStreams:[]}. Stream items: url /watch?v=<id>, type "stream", title falls back to the id, duration/views/uploaded -1, no avatar; the playlist thumbnail is the first video's.
- Add is best-effort snapshot through the extractor (concurrency 6, 4 s timeout per video); failures store NULL metadata.
- /import/playlist accepts either an object {"playlistName","videoIds"} or an array [{"name","videos":[...]}] (first entry); entries are bare ids, https://youtu.be/<id> or https://www.youtube.com/watch?v=<id> URLs (others skipped); missing name → 400; creates the playlist then adds the ids; returns the first playlistId.
- Channel groups move to 4b.
- Tests: unit tests in crates/api (name trimming, import parsing, public build); route tests in crates/server/tests/playlists_routes.rs (2 plain no-db 404s + 6 ignored DB tests through common/accounts.rs); fake 11-char video ids, extractor stub returns nothing.

## Phase 4 history (4a-4)
- Logged-in users only (same 404-without-db / 401 semantics as the other account routes); ON by default; per-user switch `users.history_enabled` (existing column, default true); when off, POST recording is a no-op but still returns success; existing rows are kept until cleared.
- Storage: `watch_history(user_id references users on delete cascade, service text default 'youtube', video_id, title, uploader_name, uploader_url, thumbnail_url, duration bigint, position_seconds bigint default 0, watched_at timestamptz, pk (user_id, service, video_id))` + index (user_id, watched_at desc); all numeric columns bigint (i64 binds need INT8).
- One row per (user, service, video): upsert, latest wins; position clamped to 0..=duration when duration is known; watched_at = record time.
- Routes, in the /x/ extension namespace, registered directly in config.rs (the API router is merged at the server root, so the served paths are exactly these): GET /x/history?limit=&before=<epoch millis> → {"items":[stream-item fields (camelCase) + "position" (seconds) + "watchedAt" (epoch millis)],"nextBefore"} (limit default 50, max 200; nextBefore = last item's watchedAt only when the page is full, else null); POST /x/history {"videoId"} → {"message":"ok"} — best-effort snapshot through the extractor (4 s timeout), failures store null title/duration; thumbnails/avatars proxy-rewritten; only valid 11-char video ids.
- DELETE /x/history/{videoId} and DELETE /x/history → {"message":"ok"} (idempotent); GET /x/history/settings → {"enabled":bool}; PUT /x/history/settings {"enabled":bool} → {"message":"ok"}.
- /x/playlist-prefs (4c-2): the per-playlist remember-positions flag — GET /x/playlist-prefs lists the user's rows as camelCase `{playlistId, rememberPositions}` in playlistId order (a missing row means remember), PUT /x/playlist-prefs/{playlistId} upserts it, DELETE /x/playlist-prefs/{playlistId} removes it idempotently; same auth/no-db semantics as /x/history.
- Tests: pure unit tests in crates/api (limit/before parsing, position clamping, settings parsing); ignored db round trip in crates/db; route tests in crates/server/tests/history_routes.rs — 1 plain no-db 404 (all 6 routes) + 6 ignored DB tests (record+list+paging, disabled no-op, user isolation, delete one/clear all, settings round trip, unauthenticated 401); all standard checks green.

## Phase 4 LibreTube sync API (4b)
- /meta and /v1 routes live at the server root next to the Piped API. They share ONE identity system with Piped: same users, same opaque session tokens (hashed in the db, with expiry and revocation), same argon2id, same registration config flag (default OFF). The response field is named "jwt" only because the client expects it; the value is our opaque token.
- /v1 errors are short text/plain bodies (the client shows them raw): 401 bad/missing token, 404 not found, 400 bad input, 409 conflict, 403 registration disabled. Account routes of the Piped API keep their {error,message} JSON.
- Both slash forms are accepted for every collection route.
- Split: 4b-1 = /meta, /v1/account/*, /v1/subscriptions[/], /v1/subscriptions/groups/*. 4b-2 = /v1/playlists, /v1/watch_history, /v1/playlist_bookmarks.
- Reuse: the 4b-1 routes call the SAME account logic (create_account, check_password in crates/api/src/accounts.rs) as the Piped register/login/delete handlers; call it, don't reimplement it, and keep the Piped behaviour and tests unchanged.

### 4b-1 contract
Auth: header `Authorization: <token>` (raw token; also accept "Bearer <token>"). Register/login return {"jwt":"<token>"}. Register/login/delete bodies use "name" (not "username") and "password". JSON field names are snake_case. Unknown keys are ignored by the client; required fields must always be present.
- GET /meta -> {"api":{"libretube-sync":"1.0.0"},"version":"<crate version>","capabilities":{"oidc":false}} (no auth)
- POST /v1/account/register {name,password} -> {"jwt"}; POST /v1/account/login {name,password} -> {"jwt"}; DELETE /v1/account/delete with JSON body {password} -> 200 empty body.
- Subscriptions: GET /v1/subscriptions/ -> [Channel]; GET /v1/subscriptions/{channel_id} -> Channel (404 when not subscribed); PUT /v1/subscriptions/ with body Channel (upsert); DELETE /v1/subscriptions/{channel_id}. Channel = {id (UC...),name,avatar (nullable),verified (bool)}. The implementation also keeps POST /v1/subscriptions/ {channelId} (subscribe) and PUT /v1/subscriptions/{channelId} {name} (rename, keeps avatar/verified) as additional routes; PUT /v1/subscriptions/ is the contract's upsert.
- Groups: POST /v1/subscriptions/groups/ {id:"",title} -> {id,title} (server generates the uuid); GET /v1/subscriptions/groups/ -> [{"group":{id,title},"channels":[Channel]}]; GET /v1/subscriptions/groups/{gid} -> same shape for one; PATCH /v1/subscriptions/groups/{gid} {id,title} -> {id,title}; DELETE /v1/subscriptions/groups/{gid}; PUT /v1/subscriptions/groups/{gid}/channels/{channel_id} (channel must be one of the user's subscriptions, else 404); DELETE /v1/subscriptions/groups/{gid}/channels/{channel_id}. Unsubscribing removes the channel from all groups (cascade).

### 4b-2 contract (done)
- Playlists: GET /v1/playlists/ -> [Playlist]; POST /v1/playlists/ {description,title,thumbnail_url?} -> Playlist; GET /v1/playlists/{id} -> {"playlist":Playlist,"videos":[CreateVideo]}; PATCH /v1/playlists/{id}; DELETE /v1/playlists/{id}; POST /v1/playlists/{id}/videos (body = JSON ARRAY of CreateVideo, appends); DELETE /v1/playlists/{id}/videos/{video_id} (first occurrence). Playlist = {id,title,description,thumbnail_url (nullable),video_count}. CreateVideo = {id (11 chars),title,thumbnail_url,duration (seconds, -1 if unknown),upload_date (epoch millis),uploader:Channel}.
- Watch history: PUT /v1/watch_history/ {"metadata":WatchHistoryItem,"video":CreateVideo} (upsert by video id; no-op returning the body when the user's history_enabled is off); PATCH /v1/watch_history/{video_id} body WatchHistoryItem -> 200; GET /v1/watch_history/{video_id} -> {"metadata","video"} (404 if absent); GET /v1/watch_history/?page=&page_size=&state= newest first by added_date (offset=(max(page,1)-1)*page_size; default page_size 20, max 100); DELETE /v1/watch_history/{video_id}; DELETE /v1/watch_history/ (clear all). WatchHistoryItem = {added_date (epoch millis), watched_state ("planned"|"watching"|"completed"|"dropped"), position_millis (nullable)}.
- Playlist bookmarks: GET /v1/playlist_bookmarks/; GET /v1/playlist_bookmarks/{public_playlist_id}; POST /v1/playlist_bookmarks/ body ExtendedPublicPlaylist; DELETE /v1/playlist_bookmarks/{public_playlist_id}. ExtendedPublicPlaylist = {"playlist":{id,title,description,thumbnail_url?,video_count?},"uploader":Channel}.
- [done] schema extensions for 4b-2 (4b-2a): playlist videos carry uploader channel id/name/avatar/verified and upload_date (epoch millis); watch history carries watched_state, position in milliseconds and added_date; playlist_bookmarks table; the v1 watch-history PUT respects users.history_enabled.

## Phase 4 LibreTube sync API (4b-2)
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

## 5i-1 web UI fixes (as built)
- Shared live rule: `stream_kind(live: bool, duration: i64)` in crates/web/src/card.rs (re-exported from lib.rs) returns Live only on a positive live flag, else Video; `stream_card` (search.rs, serving feed/channel/playlist cards) uses it — an unknown duration (-1) alone is no longer live. Pinning (order_feed, channel is_live) is position-only and unchanged; JSON APIs (/feed, /x, /v1) unchanged.
- /ui/playlist/{id}: page already mapped Err(ExtractError::NotFound) to the HTML 404 page (playlist.rs); the /more fragment now does the same (playlist_more NotFound arm → `fragment_not_found()`, 404 "Playlist not found."). JSON playlist routes unchanged. Note: a dead playlist whose extractor reports Unavailable still yields 502 — extractor behavior, out of 5i-1 scope.
## Feed refresh (4c-4) as built
- Debug-build stack note: `refresh_once` must keep one uniform 4-way `join!` per batch — separate 1/2/3/4-way arms instantiated their own poll state machines (each embedding full channel refresh futures, ~115 KiB), so the poll frame (~924 KiB) overflowed the 2 MiB worker stack on the first tick; the uniform-4 join! shrinks it to ~29 KiB per cycle.
- Regression test: `crates/server/tests/feed_refresh_task.rs` (`feed_refresh_task_runs_on_default_worker_stack`, ignored, real extractor chain; aborts pre-fix with SIGABRT "stack overflow", passes post-fix).
- RSS is only a change detector; the full feed items come from the extractor's channel page. The background refresher ticks every 60 s, claims up to 50 channels per cycle, refreshes at most 4 concurrently with a 60 s per-channel timeout, and runs only when a database is configured. Per-channel refresh interval: 30 min initial, halving to 15 min when a new video was found, otherwise growing x1.5 up to 6 h, with 0-20% jitter. Maintenance runs about every 10 minutes: ensure feed state for subscribed channels, prune unsubscribed state, keep feed items 30 days, cap 50 items per channel. Read path: authenticated /feed and /feed/rss serve stored items for channels refreshed within 24 hours, the unchanged live path otherwise and on any database error; unauthenticated feeds are unchanged; the read path never writes.
