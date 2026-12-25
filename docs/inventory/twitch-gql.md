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
