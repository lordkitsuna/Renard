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
