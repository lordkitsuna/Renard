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
- Piped's public JSON API stays compatible (Inventory: API below is the contract), so LibreTube/Yattee can connect. Phase 6.1 imports an old Piped database.
- YouTube extraction: the rustypipe crate behind our own `Extractor` trait (phase 1). PO tokens via rustypipe-botguard.
- Frontend: server-rendered HTML with maud, served by axum; only the video player uses a small vanilla JS file. Static assets embedded in the binary.
- sqlx with Postgres, runtime queries only (`sqlx::query_as::<_, T>()` + `FromRow`, never the `query!` macros), migrations embedded with `sqlx::migrate!`.
- Workspace: edition 2024, `license = "AGPL-3.0-or-later"`, shared versions in `[workspace.dependencies]`.

# Phases

Each sub-step fits one session.

## 1 — model + extractor (first vertical slice: /streams/{id})
- 1.1 crates/model: StreamInfo + stream/format/subtitle types for /streams/{id}; deps serde, serde_json, thiserror.
- 1.2 crates/extractor: async `Extractor` trait + rustypipe impl, PO tokens via rustypipe-botguard.
- 1.3 end-to-end test: /streams/{videoId} from rustypipe into the model (network test, gated).

## 2 — proxy
- 2.1 videoplayback fetch + passthrough (qhash/range/host; 200→206 range correction).
- 2.2 image proxy.
- 2.3 DASH/HLS manifest rewriting (localize_url).
- 2.4 allowlist + header policy (8 domains, filtered header forwarding, CORS).

## 3 — server + public API
- 3.1 crates/server: config.toml + env overrides, axum router, /version + health.
- 3.2 /streams/{videoId} handler (extractor wired).
- 3.3 /channel/{channelId}, /c/{name}, /user/{username}.
- 3.4 /search, /nextpage/search, /suggestions (additive, used by clients).
- 3.5 playlists: /playlist/{playlistId} + videos + nextpage (additive).
- 3.6 /comments/{videoId}, /nextpage/comments/{videoId}.
- 3.7 /trending, /feed/unauthenticated, /nextpage/channel/{channelId}.

## 4 — db + accounts
- 4.1 crates/db: pool + migrations (port the liquibase schema), users.
- 4.2 register/login/logout + session auth.
- 4.3 subscriptions: /user/subscriptions + local (unauthenticated) subscriptions.
- 4.4 /feed + background refresh thread.
- 4.5 user playlists: CRUD + add/remove videos.
- 4.6 cleanup timers: feed retention, orphaned playlist entries.

## 5 — web frontend
- 5.1 maud layout, embedded assets, page router.
- 5.2 watch page + video player (vanilla JS).
- 5.3 home/trending + search results.
- 5.4 channel page.
- 5.5 login/register/preferences pages.
- 5.6 feed + subscriptions + history pages.
- 5.7 playlist + import pages.
- 5.8 404.

## 6 — import + packaging
- 6.1 import tool from an old Piped database.
- 6.2 systemd unit + install doc.
- 6.3 release build.

## 7 — extras (one sub-step each, per the feature table)
- 7.1 SponsorBlock + dearrow endpoints
- 7.2 RYD
- 7.3 LBRY
- 7.4 captcha
- 7.5 matrix federation
- 7.6 geo restriction + consent cookie
- 7.7 S3 storage (optional)
- 7.8 pubsub (optional; otherwise feed refresh only)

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

Note: the old backend also serves additive endpoints not in the spec — /suggestions, /playlist/{playlistId}, /version, /sponsors/{videoId}, /dearrow, /webhooks/pubsub (GET+POST), auth endpoints — see ServerLauncher.java (Inventory: config & jobs). They are covered in phases 3–7 and break nothing.

# Inventory: DB

7 entities, 34 column rows (JPA, `reference/Piped-Backend/src/main/java/com/piped/entity/`):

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

# Inventory: proxy

piped-proxy request flow (10 lines, `reference/piped-proxy/src/`):

1. `finalize_url()` filters out `qhash`, `range`, `rewrite` from the query map and re-appends `qhash` if present (utils.rs:13-54).
2. `localize_url(url, host)` extracts the host, inserts a `host` param, calls `finalize_url()` (utils.rs:57-81).
3. CORS on every response: `Access-Control-Allow-Origin/-Headers/-Methods: *` (main.rs:148-150).
4. Header policy: allows `access-control*` and `host`; rejects `authorization`, `cookie`, `content-type` (main.rs:160-179, filter at :174).
5. `qhash` query param is required and must be exactly 8 chars (main.rs:298-303).
6. `host` query param is required (main.rs:358-363).
7. Target domain is validated against `ALLOWED_DOMAINS` (main.rs:377-378; list at main.rs:135: youtube.com, googlevideo.com, ytimg.com, ggpht.com, googleusercontent.com, lbryplayer.xyz, odycdn.com, ajay.app).
8. `ump` query param marks UMP telemetry streams (main.rs:402).
9. Allowed request headers are forwarded to upstream, allowed response headers forwarded back (main.rs:464-486).
10. `range` + upstream `content-length` trigger a 200→206 correction with Content-Range (main.rs:491-492); DASH/HLS manifest URLs and thumbnails are rewritten through `localize_url()` (main.rs:588-592).

Query params read: qhash (8-char), range, rewrite, ump, host, c (ANDROID/WEB), expire, mime, clen.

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
