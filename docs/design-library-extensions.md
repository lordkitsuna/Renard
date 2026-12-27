# Design: media-server library extensions (12-10)

The media-server integration (owner decision 11-20, `docs/DECISIONS.md`) shows a user's
YouTube and Twitch subscriptions as a library: channels as folders, items from `/x/feed`,
playback through `/x/hls/…`. The routes exist; four things the library needs do not.
This file is the design for them. The external contract is written up separately for the
other project's coordinator (integration guide, Claude doc); this file is how we build it.

All changes are additive under `/x/`. The Piped API is untouched. Each part gets an entry
in `/config` `extensions` when it ships, so the client can tell what it may rely on.

| Part | Extension name | Steps |
| --- | --- | --- |
| A. Members-only and age-restricted flags, error reasons | `itemFlags` | lib-1, lib-2 |
| B. Channel banner and description | `channelMeta` | lib-3 |
| C. Twitch artwork and the end of a broadcast | `twitchArtwork` | lib-4, lib-5 |
| D. YouTube live in the feed and the live list | `youtubeLive` | lib-6 |

## A. Members-only and age-restricted flags

Today `/x/feed` and `/x/streams/youtube/{id}` always say `null` for both. Nothing we store
carries them: the channel's Videos tab shows a "Members only" badge that the vendored
parser drops, and age restriction is only visible from a player call.

Meaning of the fields (unchanged contract): `true` / `false` once known, `null` while not.

**Where the answers come from**

1. *Channel listing, free.* The vendored rustypipe `VideoBadgeStyle` only knows
   `BADGE_STYLE_TYPE_LIVE_NOW`. Add `BADGE_STYLE_TYPE_MEMBERS_ONLY` (old
   `metadataBadgeRenderer` shape) and, for the current lockup view models, a badge whose
   icon is the members badge (`BADGE_MEMBERS` / `SPONSORSHIP_STAR`); text matching is the
   last resort because it is localised (our requests are `hl=en`). Expose
   `VideoItem.is_members_only`; convert it to `StreamItem.members_only` (cache form only,
   like `is_live`, so the Piped JSON stays byte-identical). The refresher writes it to the
   new feed-row column. Members-only videos found this way are `membersOnly: true`;
   everything else from the listing stays `null` (absence of a badge is weak evidence).
   As built: the badge is written only where `members_only` is still unknown, because
   "members first" (early access) videos keep the badge after they turn public and a
   player answer is better evidence.
   The patch is listed in the rustypipe fork's `RENARD-CHANGES.md` like the earlier ones.
2. *Every player answer, free.* Any `/streams`, `/x/streams/youtube`, `/x/hls`, watch page
   or prefetch call already asks the player. Record what it learned per video:
   - success: `age_restricted = false`, `members_only = false`;
   - `ExtractError::is_age_restricted()`: `age_restricted = true`;
   - new `ExtractError::is_members_only()` (markers: "members-only", "join this channel",
     "available to this channel's members"; same style as `AGE_MARKERS`):
     `members_only = true`.
   Bot walls, throttling and network errors record nothing.
3. *Optional background check.* `[feed] check_new_items` (default **off**) runs one
   detail fetch per newly discovered video, at most `check_rate_per_hour` (default 120),
   which also warms the stream cache. Off by default because it multiplies player calls
   and the cloud address is already bot-walled at times. Owner may turn it on per
   instance.

As built, the recorder hooks into `CachedExtractor`'s upstream fetch
(`with_playability_recorder`), so every route is covered and cached answers are not
recorded twice; rustypipe's own `UnavailabilityReason` is kept as `UnavailableKind`.

**Storage.** New table `item_flags (service, video_id, members_only bool NULL,
age_restricted bool NULL, checked_at timestamptz)`, primary key `(service, video_id)`.
Keyed by video, not by channel, because player answers do not know the channel. A
listing badge upserts `members_only = true` only; a player answer upserts both columns it
knows and never overwrites a `true` from the listing with `NULL`.

**Read path.** `/x/feed` reads `item_flags` for the page's YouTube ids in one query.
`/x/streams/youtube` answers `false` for both after a successful fetch (`null` for an
upcoming video), without a database read.

**Error reasons (also part of `itemFlags`).** Playback failures today are
`{error: "unavailable", message}` with HTTP 500, so a client can only read the text. Add a
machine-readable `reason` to the error body of the `/x/` routes and `/streams`:
`age_restricted`, `members_only`, `private`, `removed`, `offline` (Twitch), `geo_blocked`,
`unavailable` (anything else). Status codes: 403 for `age_restricted` / `members_only` /
`private` / `geo_blocked`, 404 for `removed`, 503 for `offline`. The Piped `/streams`
keeps its current status for LibreTube and only gains the field. Classified in
`ApiError::from(ExtractError)` from the same marker lists.

## B. Channel banner and description

`/x/subscriptions` returns `banner: null` and `description: null`, and its `name` and
`avatar` are whatever was stored at subscribe time (they go stale).

**Storage.** New table `channel_meta (service, channel_id, name, handle, avatar_url,
banner_url, description, fetched_at)`, primary key `(service, channel_id)`. Per channel,
shared by all subscribers.

**YouTube.** The refresher already calls `extractor.channel(id)` whenever RSS shows a new
video, and that answer carries `name`, `avatar_url`, `banner_url`, `description`. Upsert
`channel_meta` from it (no extra call). Channels that rarely upload would never refresh,
so each refresher round also picks up to 10 subscribed channels whose meta is missing or
older than 7 days and fetches them regardless of RSS (storing their items too).

**Twitch.** Add `description`, `bannerImageURL` and `profileImageURL(width: 300)` to the
batched users query the live poller already sends every 2 minutes. Write `channel_meta`
only when a value changed or the row is older than 24 h, so the poll does not churn
writes. (`profileImageURL` is already in `USERS_QUERY` but never parsed; `GqlUser` gains
the three fields.) Field names to confirm against a live GQL answer in the step.

As built: the Twitch fields went into their own `UsersMeta` query (run hourly for
channels whose data is older than 24 h) instead of the 2-minute poll, so a field Twitch
renames can only stop the display data, never the live poll; the YouTube catch-up runs
in the 10-minute maintenance round (10 channels, about 60 an hour). Twitch images are
proxied through `/proxy/twitch/` (`api::proxy_images::proxy_any_image`): the image route
only serves YouTube's hosts.

**Read path.** `/x/subscriptions` takes `name`, `avatar`, `banner`, `description` from
`channel_meta`, falling back to the subscription row, all images proxied. The web UI's
subscription and channel lists can use the same fresher names and avatars.

## C. Twitch artwork and the end of a broadcast

Today a Twitch feed item is `{type: "stream", title}` with id `live-<startedMs>`: no
thumbnail, channel name, avatar or login, and after the stream ends it stays
`kind: "live", live: false` with nothing to play.

**Poll query.** Extend the live poller's users query with
`stream { previewImageURL(width: 640, height: 360) game { displayName } archiveVideo { id } }`
and the user's `displayName` / `profileImageURL`. `twitch_live` gains `name`, `avatar_url`,
`game`, `archive_vod_id`.

As built (lib-4): live previews are not taken from the poll answer but built at read
time from the login (`previews-ttv/live_user_<login>-<w>x<h>.jpg`, the address Twitch
serves them at), so the poll query only gained `game { displayName }`, a field the
playback query already used. Items stored before lib-4 take login, name and avatar from
`channel_meta`.

**Feed payload at stream start.** The feed row written by `twitch_apply_round` carries
`title`, `uploaderName` (display name), `uploaderAvatar`, `uploaderUrl`
(`/channel/twitch/<login>`), `login`, `game`, `vodId` (if Twitch already reports the
archive). On later rounds of the same stream, `vodId` and `title` are updated in place.

**Thumbnails, sized and signed.** The 11-20 decision planned a `thumbnailTemplate` with
`{width}x{height}` placeholders. That cannot work behind the proxy: `qhash` signs the
upstream path, so a client-filled placeholder breaks the signature. Instead the API
returns `thumbnail` (640x360) plus `thumbnails: [{url, width, height}]` for 320x180,
640x360 and 1280x720, each proxied and signed. Live previews change every few minutes
and Twitch serves them at a fixed URL, so live thumbnails carry a signed `t=<now/300s>`
pair to defeat caches in between. `thumbnailTemplate` is dropped from the contract.

As built (lib-5): the live poll already reads `stream.archiveVideo { id }` (checked live:
while live it names the VOD being recorded, whose thumbnail is a `vod-secure.twitch.tv`
"processing" placeholder), so the item knows its `vodId` before the stream ends and is
`vod` from the moment it ends. After each poll round up to 20 finished broadcasts are
looked up with `video(id)`: the unsized `previewThumbnailURL` is a `{width}x{height}`
template on `static-cdn.jtvnw.net`, filled at three sizes and signed when read; a
placeholder is retried up to 30 rounds. A channel that starts a new stream without an
offline round ends its previous broadcast too.

**When the stream ends** (the poll sees the channel go offline):

- the poller asks once for the archive VOD (`video(id)` with `previewThumbnailURL`,
  `lengthSeconds`, `createdAt`) and stores it in the item payload: `vodId`, `duration`,
  VOD thumbnails, `expiresAt` (created + channel retention, already computed by the VOD
  routes);
- `/x/feed` then reports `kind: "vod"` (playable at `/x/hls/twitch/vod/{vodId}.m3u8`)
  or, with no VOD (archiving off, deleted, sub-only, expired), `kind: "ended"`, which is
  not playable and keeps the channel avatar as its image.

This changes the Twitch item contract from `kind: "live", live: false` to `vod` / `ended`.
Nothing integrates against the old form yet, so the change is made now, before the
other project builds on it.

**`/x/live`** items gain `thumbnail`, `thumbnails`, `avatar`, `game`, and `itemId` (the
feed item id of the current broadcast), so the live row and the library item link up.

**Batch item lookup.** A library that synced an item while it was live needs its later
state, but the feed only delivers new items. New route
`GET /x/feed/items?ids=service:channelId:id,…` (at most 100) returns the current
feed form of stored items, from the database only, no upstream calls; unknown ids are
listed under `missing`. The client calls it for items it holds as `live` once their
channel leaves `/x/live`, and can use it to recheck flags. Also the pruning answer for
deleted YouTube videos: the refresher's 200-item window means a video missing from the
store is reported as `missing`.

## D. YouTube live

Today YouTube live streams barely appear: the refresher stores the channel's Videos tab,
which normally excludes live streams, and `kind: "live"` exists only on
`/x/streams/youtube/{id}`. `/x/live` is Twitch-only.

**Discovery.** RSS lists live and upcoming streams with normal entries. When RSS shows an
id that the Videos tab answer lacks, the refresher fetches the channel's Live tab once
(`extractor.channel_tab` with the `livestreams` tab data) and stores those items as well,
with the rustypipe `is_live` / `is_upcoming` flags as feed-row columns.

**Live state.** New table `youtube_live (channel_id, video_id, title, viewers,
started_ms, updated_at)`, like `twitch_live`. A small poller (every 3 minutes) re-fetches
the Live tab only for channels that either have a `youtube_live` row or an upcoming item
scheduled between 30 minutes ago and 10 minutes ahead. That keeps the cost to a few
calls per round for an ordinary subscription list. A stream that is no longer live drops
its row; the video id stays the same and becomes a normal video.

As built (lib-6): the live check reads the Live tab through a new
`Extractor::channel_tab_fresh` (default `channel_tab`; the cache layer goes upstream and
stores nothing), because channel tabs are cached for 30 minutes. Live items are dated by
their first-seen start so the newest-50 trim keeps them; undated upcoming items from the
Live tab are not stored. The lost vendor patch 7 assignment (`is_live`/`is_upcoming` on
lockup items) was restored; `net_channel_live_tab_marks_live_streams` covers it.

**Read path.** `/x/feed`: a YouTube item with a `youtube_live` row is
`kind: "live", live: true` with `viewers` and `startedMs`; after the stream it is
`kind: "video"` again (YouTube keeps the recording under the same id; if the channel
removes it, the batch lookup reports it `missing`). `/x/live` lists YouTube entries next
to Twitch ones with the same fields and `service: "youtube"`, `id` = channel id,
`itemId` = video id.

## Steps

Each step is one session and one commit, with the usual checks. Order follows what the
library sees first.

1. **lib-1** (done 12-11) `item_flags` table; record outcomes from player answers; `is_members_only`
   markers; error `reason` field and statuses; read path in `/x/feed` and `/x/streams`.
2. **lib-2** (done 12-11) vendor members-only badge; `StreamItem.members_only` (cache form);
   refresher writes the flag; `[feed] check_new_items` background check (default off);
   `itemFlags` extension.
3. **lib-3** (done 12-11) `channel_meta`; YouTube upsert on refresh plus the 10-per-round backfill;
   Twitch fields in the poll query; `/x/subscriptions` reads it; `channelMeta`.
4. **lib-4** (done 12-11) Twitch poll fields, `twitch_live` columns, enriched feed payload, sized
   signed thumbnails, `/x/live` images and `itemId`.
5. **lib-5** (done 12-11) Twitch end of broadcast: VOD lookup, `vod` / `ended` kinds,
   `GET /x/feed/items`; `twitchArtwork`.
6. **lib-6** (done 12-11) YouTube Live-tab discovery, `youtube_live` and its poller, feed `live` kind,
   YouTube entries in `/x/live`; `youtubeLive`.

Tests per step: DB tests for each new table and query; route tests in
`server/tests/x_feed_routes.rs` / `twitch_live_routes.rs` with stub extractors and stub
GQL answers (members-only badge fixture, age wall, VOD archive, Live tab); one `net_`
check each for the Twitch query fields and the YouTube Live tab, run on the helper.

## Decisions taken here (owner may overrule)

- Background new-item check exists but is off by default.
- Twitch items move to `vod` / `ended` after the broadcast; `thumbnailTemplate` replaced
  by fixed signed sizes.
- Item identity for lookups is `service:channelId:id` (Twitch item ids are only unique
  within a channel).
