# Android app: web features and their API coverage

Audit of android-0 (12-25), read from the code at `ec9c181`; nothing here was
tried against a running server. A1–A9 are the API extensions of
`STARTER_PROMPT.md`; G1–G6 are gaps this audit adds (listed at the end).

Coverage: **yes** = the app can use it as it is; **part** = usable with a
listed limit; **no** = only the web UI has it.

"Session" below is the token from `POST /login`, sent as `Authorization:
Bearer <token>`. API keys (`Authorization: Key ...`) are not enough for the
app: cookies, Twitch linking, chat sending and key management refuse them.

## Account and settings

| Web feature | Endpoint | Coverage | Gap |
| --- | --- | --- | --- |
| Sign in, sign out | `POST /login`, `POST /logout` | part | No device name, list or revocation; the token expires after `session_ttl_days` (90 by default). Done: `/x/app/v1/sessions` (A2) |
| Who am I, admin flag, server features | `/config` `extensions` | part | Lists route groups only: no account, admin flag, SABR/keeper state or Twitch link. Done: `GET /x/app/v1/me` (A1) |
| YouTube cookies: save, status, test, remove | `/x/youtube/cookies`, `/x/youtube/cookies/test` | yes | Whether the keeper holds the session is in `/x/app/v1/me` |
| Link a Twitch account | `POST /x/twitch/link/start`, `GET /x/twitch/link/{linkId}`, `GET`/`DELETE /x/twitch/account` | yes | |
| Twitch ad-free token: save, status, remove | `/x/twitch/session` | yes | G1, built in api-app-5 |
| API keys | `/x/api-keys*` | yes | |
| Preferences (quality, codec, buffer, subtitles, theme, feed defaults) | `GET`/`PATCH /x/preferences` | yes | |
| SponsorBlock categories, audio only, normalize volume, wide player | none: kept in each browser's localStorage | n/a | Keep on the device (DataStore), unless the owner wants them synced |
| Admin overview | `GET /x/admin/overview` | yes | Answers 404 to non-admins; the app should ask A1 first |

## Feed and subscriptions

| Web feature | Endpoint | Coverage | Gap |
| --- | --- | --- | --- |
| Feed, YouTube and Twitch | `GET /x/feed`, `GET /x/feed/items` | part | Oldest discovery first, up to 200 a page: good for syncing into Room, but there is no "newest page first" for a first start. Done: `GET /x/app/v1/feed`, whose `syncCursor` continues on `/x/feed` (A6) |
| Live now | `GET /x/live` (long-poll with `since` and `wait`) | yes | |
| Filter by subscription group | `/x/feed?channels=` plus `/v1/subscriptions/groups*` | part | The app filters by the group's channels itself; groups hold YouTube channels only (the web UI has the same limit) |
| Hide watched | none on `/x/feed` | part | Filter on the device from `/x/history`, or `hideWatched` on `/x/app/v1/feed` (A6) |
| New since last visit | none: the last visit is recorded by the web page | part | Keep it on the device, or add it to A6 |
| Group the feed by channel | none needed | yes | Presentation only |
| Subscriptions list | `GET /x/subscriptions` | yes | |
| Subscribe, unsubscribe (YouTube) | `POST /subscribe`, `POST /unsubscribe`, `GET /subscribed` | yes | |
| Follow Twitch channels | `POST /x/import/twitch` with logins | yes | One login works as "follow" |
| Unfollow (any service) | `DELETE /x/subscriptions/{service}/{id}` | yes | |
| Subscription groups: create, rename, delete, channels | `/v1/subscriptions/groups*` | yes | One request per channel added or removed |
| Import, export | `/x/import/subscriptions`, `/x/export/subscriptions` | yes | |

## Browse

| Web feature | Endpoint | Coverage | Gap |
| --- | --- | --- | --- |
| Search, result types, more results | `/search`, `/nextpage/search` | yes | |
| Search suggestions | `/suggestions` | yes | |
| Channel page, tabs, more items | `/channel/{id}`, `/channels/tabs`, `/nextpage/channel/{id}`, `/@/{handle}` | yes | |
| YouTube playlists | `/playlists/{id}`, `/nextpage/playlists/{id}` | yes | |
| Twitch channel, past broadcasts | `/x/streams/twitch/{login}`, `/x/channels/twitch/{login}/videos` | yes | |
| Clip links | `/clips/{id}` | yes | |
| Trending | `/trending` answers `[]` | n/a | The web UI has no trending page; leave it out |

## Watch

| Web feature | Endpoint | Coverage | Gap |
| --- | --- | --- | --- |
| Title, description, chapters, related, captions, storyboards, loudness | `/x/streams/youtube/{id}` | part | Always fetched as a guest. For a video YouTube bot-checks, the web page retries signed in (`watch_streams` in `crates/web/src/watch.rs`); the app gets an error although `/x/dash` could play it. Done (A3): `/x/app/v1/watch/{id}` fetches as the viewer |
| Playback | `/x/dash/{id}.mpd`, `/proxy/sabr/...` | part | See "Media requests" below; tested with the app's header (A4) |
| Live playback (YouTube) | `hls` in `/x/streams/youtube/{id}` | yes | `/x/dash` answers 404 for live videos |
| Fallback when a SABR stream dies | `/x/dash/{id}.mpd?plain=1` | yes | The app must do this itself, as `player.js` does |
| Quality, speed, audio language, sleep timer, audio only | none needed | yes | Player features |
| SponsorBlock | `/sponsors/{id}?category=["sponsor",...]` | yes | `category` is a JSON array |
| DeArrow | `GET /dearrow` | yes | **The web UI does not use it**: new in the app, not parity |
| Transcript | `/x/transcript/{id}` | yes | |
| Comments, replies | `/comments/{id}`, `/nextpage/comments/{id}` | yes | |
| Up next, autoplay, playlist queue | computed in `watch_next.rs` and `playlist_queue.rs` | part | The rule is simple (next in the playlist, else first related video); `upNext` in A3 is the related-video half; the app knows its own playlist |
| Resume position, recording progress | `GET /x/history/{id}`, `POST /x/history` | yes | Whole seconds. Done (A6): `POST /x/app/v1/progress` for progress made offline |
| Everything in one request | `/x/app/v1/watch/{id}` | yes | Done (A3); comments and transcript stay separate |

## Live chat and Twitch

| Web feature | Endpoint | Coverage | Gap |
| --- | --- | --- | --- |
| YouTube live chat, replay | `/x/chat/youtube/{id}`, `/x/chat/youtube/replay/{id}` | yes | |
| Twitch live, VODs | `/x/hls/twitch/{login}.m3u8`, `/x/hls/twitch/vod/{id}.m3u8` | yes | Ad-free viewing works with a session |
| Twitch chat, emotes, VOD chat | `/x/chat/twitch/{login}`, `.../assets`, `/x/chat/twitch/vod/{id}` | yes | |
| Send Twitch chat | `POST /x/chat/twitch/{login}/send` | yes | Only when `/config` lists `chatSend` |
| Twitch VOD resume position | `/x/app/v1/progress`, `/x/app/v1/progress/twitch/{vodId}` | yes | G2, built in api-app-5. The web player uses localStorage (`rp:pos:tw:{id}`) |

## Library and downloads

| Web feature | Endpoint | Coverage | Gap |
| --- | --- | --- | --- |
| History: list, remove, clear, pause | `/x/history*` | yes | No change cursor. A6 |
| Own playlists: create, rename, describe, delete, add, remove | `/v1/playlists*`, `/user/playlists*` | yes | Read them through `/v1/playlists/{id}`: `/playlists/{id}` answers `public, max-age=600`, so an HTTP cache shows old contents after an edit |
| Reorder a playlist | none | n/a | The web UI can't either; new feature if wanted |
| "Don't remember positions" per playlist | `/x/playlist-prefs*` | yes | |
| Audio download | `/x/download/{id}/audio` | yes | Supports `Range` |
| Video download | `/x/download/{id}/formats`, `/x/download/{id}/video` | yes | A5, built in api-app-4: the picture only, `/audio` is fetched beside it |
| New-upload and go-live notifications | `/x/app/v1/notifications`, `.../channels` | yes | A7, built in api-app-4 |

## Media requests (A4)

- `/x/dash` and every `/proxy/sabr/...` request identify the viewer
  (`viewer_id` in `crates/api/src/sabr_proxy.rs`). A SABR segment is served
  only to the viewer who opened the stream, so its URL signature is not
  enough: the player must send the session header on **every** segment.
- An API key identifies its user there too (key-viewer, 12-28), like a
  session token.
- ExoPlayer can do this through its OkHttp data source. Casting usually
  can't, so signed URLs bound to the session are needed only for that.
- The header must go only to the configured Renard server, never to another
  host after a redirect.
- A first SABR open can take about 15 s; the app's manifest timeout must
  allow for wait tickets (the web player allows 45 s).
- api-app-3 tests the header rule with a fake stream (owner, other user,
  nobody; with a range). Not checked yet: ExoPlayer seeking against a real
  kept session. That comes with android-3.

## Gaps this audit adds

- **G1. Twitch ad-free token over JSON:** status, save and remove, with the
  same checks as the settings page. Built in api-app-5.
- **G2. Twitch VOD positions:** `watch_history` has a `service` column, but
  the routes accept YouTube ids only. Built in api-app-5.
- **G3. Schema coverage:** `docs/openapi.json` (served at `/x/openapi.json`;
  `openapi.rs` only includes it) describes 18 paths for a media server.
  Missing then: preferences, cookies, Twitch linking, chat, transcripts,
  DASH, downloads, playlists, groups, search, channels and comments.
  Preferences, cookies, Twitch linking, chat and downloads are in now. Each api-app
  step must add what its screens use, else generated models are incomplete.
- **G4. Private caching:** `/x/feed`, `/x/live`, `/x/history`,
  `/x/subscriptions`, `/x/preferences` and `/x/youtube/cookies` send no
  `Cache-Control`. The example nginx config caches images only, so nothing
  leaked there. Done in api-app-1: `private, no-store`.
- **G5. Error bodies:** Three shapes exist. `/x/` errors are `{error,
  reason?, message}`, but account errors put the message text in `error`
  instead of a kind, and `/v1/` errors are plain text. Done in api-app-1
  for `/x/` (`code`); the Piped and `/v1/` routes keep their form.
- **G6. Password change:** no route or page has it (open since audit-1).
  Not needed for parity.
