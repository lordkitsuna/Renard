# Inventory: Twitch GQL search

Facts for `crates/sources/src/twitch/search.rs` (twitch-search-1), probed
live on 2026-12-25 with the public web client id and no integrity token.

| Field | Works | Notes |
|---|---|---|
| `searchFor` (what twitch.tv's search box uses) | no | "failed integrity check" |
| `searchUsers(userQuery, first)` | yes | `first` up to 100; `followers { totalCount }`, `stream { id }` when live |
| `searchStreams(userQuery, first)` | yes | live streams only; `previewImageURL(width, height)`, `broadcaster { login ... }` |
| `after` (a cursor) on either field | no | fails the integrity check: one page only |
| VOD (saved broadcast) search | none | no field answers without integrity; VODs are on each channel's page |

- Both fields go in one request (the `Search` operation, `SEARCH_QUERY`).
- Logins in answers are checked to be ASCII letters, digits and `_`
  before they become `/ui/tw/{login}` links.
- The web search asks for 40 of each. "All" loads the Twitch row with a
  separate htmx request (`/ui/search/twitch`), so a slow or throttled
  Twitch never delays the YouTube results.

## HTTP client and VOD requests

- Redirects (decisions-e): the Twitch clients (`TwitchSource::web`,
  `TwitchOAuthClient::web`) follow at most 10 redirects, and only to `https`
  URLs on `ttvnw.net`, `jtvnw.net`, `twitch.tv` or `cloudfront.net` or a
  subdomain (suffix match on a dot boundary; `twitch/redirect.rs`). Any
  other target is not followed: the caller sees the 3xx and fails.
- A VOD page (`/ui/tw/v/{id}`) and `/x/streams/twitch/vod/{id}` fetch only
  the metadata (`vod_details`: one GQL `VodData` request). The playback
  token and the usher master (`vod_master`: two requests) are fetched by
  `/x/hls/twitch/vod/{id}.m3u8` when the player starts, so a VOD the viewer
  may not play (subscriber-only: no `videoPlaybackAccessToken`) shows its
  error then, as a 404 from the master route.
