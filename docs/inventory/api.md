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

## Extensions (`/config` → `extensions`)

`/config` lists the non-upstream capability groups in an `extensions` key
(as of 5j-2): `apiKeys` (`GET|POST /x/api-keys`,
`DELETE /x/api-keys/{id}` — per-user API keys accepted as `Authorization: Key
<key>` on the authenticated API, each with its own inbound rate bucket, managed
in `/ui/settings`), `chat` (`GET /x/chat/twitch/{login}`: one Twitch
channel's chat as `text/event-stream`, `event: chat` + camelCase
`ChatEvent` JSON; `GET /x/chat/twitch/{login}/assets`: camelCase
`{badges, emotes}` of badge/third-party-emote images, URLs already proxied
server-side, `no-store`; `GET /x/chat/twitch/vod/{id}?offset=<s>` or
`?cursor=<opaque>`: one page of VOD chat replay, `{"messages":
[{offsetSeconds, camelCase ChatMessage fields}], "nextCursor"}`, `no-store`;
Twitch-chat is `/x/`-only and never appears in
Piped-compatible routes or JSON), `youtube-chat` (`GET
/x/chat/youtube/{videoId}`: a live YouTube video's chat, read-only, the
same SSE shape; one shared poller per video; emoji images already proxied,
standard emoji as glyphs; no chat replay; web UI only), `dash-manifest` (`/x/dash/{videoId}` —
plain byte-range MPD, or the SABR session manifest for SABR-backed videos:
static `SegmentList` with per-segment signed proxy URLs; yt-auth-4: when
YouTube refuses the guest fetch with a sign-in / bot / age wall and the
viewer — bearer token or the web UI's session cookie — has stored YouTube
cookies, the player response is fetched once more as that viewer and served
through the viewer's own SABR stream; otherwise the original refusal),
`sabr-segments`
(`GET|HEAD /proxy/sabr/{sid}/{itag}-{lastModified}/init|{sequence}` —
signed, sid-bound SABR init/media segments, Range-aware, `no-store`), `feed`
(`/x/feed` discovery-order cursor-paged feed), `hls`
(`/x/hls/{videoId}` master playlist, `/x/hls/{videoId}/{itag}` byte-range
media playlists, plus the Twitch live pair `/x/hls/twitch/{login}.m3u8` and
`/x/hls/twitch/{login}/{quality}.m3u8`), `history`
(`/x/history*`), `live` (`/x/live`: followed Twitch channels that are live
now, viewers first; `/x/feed` items carry `kind: "live"` plus `live`,
`viewers` and `startedMs` for them), `ltsync-v1` (`/meta`, `/v1/*`),
`music-search` (`/search`
music filters), `playlist-prefs` (`/x/playlist-prefs*`), `ryd` (dislikes
merged into `/streams/{videoId}`, only when the ryd section is enabled),
`sponsorblock-relay` (`/sponsors/{videoId}`), `streamsDetail`
(`/x/streams/{service}/{id}` stream metadata with feed fields),
`twitch-live-playback` is not an extension name: live Twitch playback is served
by the existing `streamsDetail` and `hls` paths —
`GET /x/streams/twitch/{login}` answers our own (never Piped) shape for a live
channel: `service`, `id`, `login`, `name`, `title`, `game`, `viewers`,
`startedMs`, `playlistUrl` (our `/x/hls/twitch/{login}.m3u8`) and `variants`
(`label`, `height`, `width`, `bandwidth`, `frameRate`, `audioOnly`) for the
quality selector; both playlist levels are rewritten to our own URLs
(`{playlistUrl}` → `GET /x/hls/twitch/{login}/{name}.m3u8?u=…`, where `u` is
the percent-encoded upstream variant URL, re-validated before any fetch) and the
segments and init maps are streamed through `/proxy/twitch/{path}?host=…`,
which fetches only https URLs under `ttvnw.net` or `jtvnw.net` and refuses
anything else. Playlists are `Cache-Control: private, no-store` (the GQL
access token is fetched per request and never cached). Offline channels answer
503 "channel is offline", unknown logins 404, and Twitch never appears in any
Piped-compatible response. `twitchVods`
(`GET /x/streams/twitch/vod/{id}` answers our own shape for one VOD: `title`,
`channel`, `lengthSeconds`, `createdAt` and `expiresAt` (both Unix ms),
`mutedSegments` (`startSeconds`/`lengthSeconds`) and `hls` — our master URL
`/x/hls/twitch/vod/{id}.m3u8`; that master and each variant
`/x/hls/twitch/vod/{quality}.m3u8?u=…` keep the VOD's full segment list
(`#EXT-X-PLAYLIST-TYPE:VOD` and `#EXT-X-ENDLIST` survive verbatim, unlike live
playlists) and rewrite every media URL to `/proxy/twitchvod/{path}?host=…`,
which accepts only a `qhash`-verifiable https URL on a `*.cloudfront.net` host
with a `.ts/.m3u8/.aac/.mp4/.m4s` path suffix, never follows a redirect, and
answers 400 for anything unsigned, tampered or off that allowlist;
`GET /x/channels/twitch/{login}/videos?cursor=` pages the channel's VODs
(`items`: `id`, `title`, `createdAt`, `lengthSeconds`, `viewCount`,
`thumbnail`, `game`; plus `nextCursor`). `expiresAt` assumes Twitch keeps
broadcasts 60 days: it is `createdAt` (publish time) + 60 days, so a VOD past
`expiresAt` is usually already deleted and any of these routes answers 404 for
it. Both playlist levels are `private, no-store`; unknown or deleted VODs 404
and upstream throttling is the same retryable 503 as for live. The web pages
ride on these routes: `GET /ui/tw/v/{id}` is the VOD page (title, channel
link to `/ui/tw/{login}`, broadcast date, length, the "expected to be
available until" notice from `expiresAt`, a muted-audio notice when the API
reports `mutedSegments`, and the Shaka island in the shared `#player-slot`;
unknown/deleted ids and non-digit ids get a friendly 404 page, throttling a
friendly 503 retry page), and `/ui/tw/{login}` lists "Past broadcasts" below
the player or the offline notice — one `/x/channels/twitch/{login}/videos`
page, each row linking to `/ui/tw/v/{id}`, the next page a plain `?cursor=`
link, thumbnails expanded and routed through the image proxy. Advertised
without a database),
`subscriptions` (`/x/subscriptions`, `POST /x/import/twitch`,
`DELETE /x/subscriptions/{service}/{id}` — Twitch follows are served here and
in `/ui/subscriptions` only, never in the Piped JSON), `subscriptions-io`
(`/x/import/subscriptions`, `/x/export/subscriptions`), `web-ui` (`/ui*`),
`youtube-urls` (YouTube-style URLs redirect to `/ui*`; `feed-extras` was
removed with 5j-2), `youtubeCookies` (yt-auth-3; session sign-in only, API
keys refused: `GET /x/youtube/cookies` → camelCase `{stored, updatedAt,
lastTestAt, lastTestResult}` (ms timestamps; result `working` /
`bot_check` / `expired` / `invalid`), never the cookie itself;
`PUT /x/youtube/cookies` with `{"cookies": "<cookies.txt export or Cookie
header>"}` (≤ 32 KiB; needs `SAPISID` plus `SID` / `__Secure-1PSID` /
`__Secure-3PSID`; 400 with a reason that never quotes a value; storing
clears the last result) → the status; `DELETE /x/youtube/cookies` → 204;
`POST /x/youtube/cookies/test` → `{result}` after one signed-in player
request for a fixed public video, at most once a minute per user (429 +
`Retry-After`), 404 without stored cookies, 502/503 (nothing recorded) when
the failure says nothing about the cookies).
`apiKeys`, `feed`, `history`, `live`, `ltsync-v1`, `playlist-prefs`,
`subscriptions` and `subscriptions-io` are omitted when no database is configured; `ryd` is
omitted when its section is disabled; `youtubeCookies` needs a database and
a sealing secret (`[twitch] token_key`, else `[proxy] hash_secret`) and
answers 503 without the secret. A new extension must add its name to this list AND to the const
list in `crates/api/src/extensions.rs` (the single source of truth that the
`extensions` key is built from).

## Usage notes

- `GET /rss/playlists/{id}` serves public YouTube playlists only; a user's
  own playlist (UUID id) answers 404 by design — those are private to the
  account and have no feed.
- `GET /sponsors/{videoId}` takes `category` as a JSON array, the form
  LibreTube sends: `?category=["sponsor","selfpromo"]` (URL-encoded). A bare
  `?category=sponsor` is rejected (400).
- `GET /clips/{clipId}` answers `{"videoId": "..."}` for a YouTube clip id
  (`youtube.com/clip/<id>`), cached `immutable`; unknown clips 404.
