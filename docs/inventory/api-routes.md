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
| GET /clips/:clipId | StreamHandlers.resolveClipId() (ServerLauncher.java:118) | — | P2 | [done clips-1]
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

Inbound limits on the no-account feed routes (decisions-d,
`crates/api/src/inbound_limit.rs`): `GET`/`POST /feed/unauthenticated`,
`GET /feed/unauthenticated/rss` and `GET`/`POST /subscriptions/unauthenticated`
can each make the server fetch up to 500 channels (the cap stays: LibreTube
sends whole subscription lists). They share their own per-client bucket
instead of the general one: a burst of 6, then one request per 20 s
(constants `UNAUTHENTICATED_FEED_BURST` / `_PERIOD`, not config keys; only
while `[limits] enabled`). Past it: 429 + `Retry-After`, the same answer as
the general and search limits.

Key finding: current LibreTube (master) does NOT call any unauthenticated Piped routes — all media (streams, channel, search, suggestions, playlists, trending, comments) is fetched locally via NewPipe: `MediaServiceRepository.instance` is hard-coded to `NewPipeMediaServiceRepository` (api/MediaServiceRepository.kt:47, class NewPipeMediaServiceRepository.kt:256). Only the authenticated surface (login/feed/subscriptions/playlists) still goes to a Piped instance. So P1 routes all land in phase 4, and the phase 3 order (streams → channels → search → playlists → comments → trending) builds no P2-before-P1 conflict; phase list left as is.

EXTERNAL calls (LibreTube → non-Piped hosts, not our routes):
- SponsorBlock (https://sponsor.ajay.app, api/ExternalApi.kt): POST /api/skipSegments (:33), GET /api/skipSegments/{videoId} (:45), GET /api/videoLabels/{videoId} (:52), POST /api/branding (:57), POST /api/voteOnSponsorTime (:68), GET /api/branding/{videoId} (:71).
- ReturnYouTubeDislike (https://ryd-proxy.kavin.rocks, ExternalApi.kt:20-30): GET /votes.
- GitHub (api.github.com, ExternalApi.kt:19-27): latest release check.
- LibreTube Sync Server (sync.libretube.dev, api/ltsync/LibreTubeSyncServerApi.kt:32-141): 34 v1/* calls (account, playlists, subscriptions, groups, watch history, bookmarks).
- BotGuard (dynamic URL, ExternalApi.kt:74-83): POST botguardRequest.

Route matching (ours): axum 0.8 (matchit 0.8) allows a `{a}` parameter route to overlap a
literal segment at the same level — registering both is fine, no panic.

twitch-send-1 added (session-only, `chatSend` extension when configured):
`POST /x/twitch/link/start`, `GET /x/twitch/link/{linkId}`,
`GET|DELETE /x/twitch/account`, `POST /x/chat/twitch/{login}/send`.

readiness-2 search filters (`GET /search`, `GET /nextpage/search`, `filter`
query parameter): we accept `all`, `video`, `channel`, `playlist` (Piped
names) plus `streams`, `shorts`, `films`, `shows`, `podcasts`. Upstream
maps these through NewPipe's CONTENT_FILTERS; our extractor (rustypipe)
only distinguishes item types plus a live feature, so the mapping is:
`streams` → videos restricted to live (`Feature::IsLive`), and
`shorts|films|shows|podcasts` → plain video results (closest supported).
A value that is not any of these names behaves like `all` (never 400).

readiness-2 `/channels/tabs` `data` parameter — two wire forms are
accepted, both decoded server-side into our tab response:
1. our own JSON `TabData` (`{"nextpage": ...}`), as returned by earlier
   responses from this server;
2. upstream's form: the base64 (standard or URL-safe alphabet, padding
   optional) of the Jackson JSON of a NewPipe `ListLinkHandler`
   (`{"url": ".../channels/UC…", "id": "UC…", "contentFilters":
   ["videos"], …}`), or of upstream's lighter `[["live", "UC…"], …]`
   name/id pair array. Tab names map `live|streams|livestreams` →
   livestreams, `shorts` → shorts, `playlists` → playlists; the channel
   id must be a valid `UC…` id (taken from `id`, else parsed from the
   URL). Other tabs (videos, channels, music kinds) are unsupported and
   answer 400 like malformed data.

decisions-e (12-30): `GET /feed/rss` also takes a read-only feed token
(`rft_` + 64 hex) in `authToken`; Piped's form, the session token there,
is unchanged. The token is managed at `GET|POST|DELETE /x/feed-token`
(`feed-token` extension; details in `api.md`). `docs/openapi.json` now also
lists `/x/admin/overview`, `/x/import/subscriptions`,
`/x/export/subscriptions` and the HLS variant playlists
`/x/hls/{videoId}/{itag}.m3u8`, `/x/hls/twitch/{login}/{name}.m3u8` and
`/x/hls/twitch/vod/{vodId}/{name}.m3u8`; a unit test
(`crates/api/src/openapi_tests.rs`) fails when a `/x/` route literal of
the api crate is missing from it.
