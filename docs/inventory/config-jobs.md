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
