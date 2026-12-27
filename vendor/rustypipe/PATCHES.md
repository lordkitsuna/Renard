# Vendored rustypipe 0.11.4

rustypipe is vendored (registry copy of 0.11.4, patched in place) because three
upstream bugs block the Piped API and no release fixes them yet:

1. `RustyPipeQuery::playlist` maps playlist videos from the first browse
   response's `twoColumnBrowseResultsRenderer > tab > sectionListRenderer >
   itemSectionRenderer > playlistVideoListRenderer`. YouTube no longer puts
   the videos there, so the mapping fails with `InvalidData("itemSectionRenderer
   empty")`. NewPipeExtractor instead reads the metadata from that browse
   response and fetches the first page of videos with a **second browse
   request** using a continuation token built as protobuf
   `80226972 = { 2 = "VL" + playlist_id, 3 = "CADCBgIIAA%3D%3D", 35 = playlist_id }`,
   URL-safe base64 + URL-encoded; items arrive in
   `onResponseReceivedActions[0]` (`reloadContinuationItemsCommand` /
   `appendContinuationItemsAction`).

2. `ChannelTab::Playlists` still uses the old tab parameter
   (`EglwbGF5bGlzdHMgAQ%3D%3D`, decodes to field 2 "playlists" + old field 4
   = 1), which returns 0 items; the newer form NewPipe uses is
   `EglwbGF5bGlzdHPyBgQKAkIA` (matching rustypipe's own Videos/Shorts/Live
   variants).

3. The last continuation item in list browse responses is now a
   `continuationItemViewModel` (NewPipe reads the token at
   `continuationItemViewModel.continuationCommand.innertubeCommand.continuationCommand.token`),
   but rustypipe's `YouTubeListItem` only knows `continuationItemRenderer`, so
   the token was silently dropped and `next` was `None`.

4. `comment avatar fallback`: YouTube no longer sends
   `commentEntityPayload.avatar`; the comment author avatar is now a plain URL
   string at `commentEntityPayload.author.avatarThumbnailUrl` (e.g.
   `...=s88-c-k-c0x00ffffff-no-rj`), but rustypipe only reads `avatar.image`
   (serde default = empty), so every comment avatar came back empty.
   Fallback: when `avatar.image` is empty, use the author's
   `avatarThumbnailUrl` as a one-element thumbnail list with
   width = height = the `=s<NN>` size from the URL.
5. `silence upstream warnings`: added `#![allow(warnings)]` at the crate
   root so registry-era lints inside the vendor copy don't pollute our
   clippy runs. Lint-only change, no behaviour change.
6. `music album playlist ID`: `AlbumItem` (model) now carries
    `playlist_id: Option<String>`, the album's playlist ID (`OLAK5uy_...`),
    because Piped/LibreTube open albums as `/playlist?list=<playlist id>`
    while rustypipe only stored the browse ID (`MPREb_...`). In music search
    list items the ID is read from
    `overlay.musicItemThumbnailOverlayRenderer.content.
    musicPlayButtonRenderer.playNavigationEndpoint.watchPlaylistEndpoint.
    playlistId` (present on all 20 album items in 0.11.4
    `testfiles/music_search/albums.json`); other `AlbumItem` construction
    sites (album page) set `None`.

7. `lockup item durations`: `LockupViewModel` thumbnails (channel videos,
   playlist videos, related streams) no longer carry their length badge in
   `thumbnailOverlayBadgeViewModel.thumbnailBadges[*].thumbnailBadgeViewModel`
   (the old path above; still parsed as the first attempt, now optional). The
   current shape puts it in
   `thumbnailBottomOverlayViewModel.badges[*].thumbnailBadgeViewModel` (same
   `text` + `badgeStyle` inside the badge view model). `map_lockup` now reads
   any badge of either shape: first `text` that parses as a length becomes
   `VideoItem.duration`; `is_live`/`is_upcoming` only on positive evidence
   (badge text `LIVE`/`LIVE NOW`/`Upcoming` or a badge style containing
   `LIVE`/`UPCOMING`). `VideoItem.duration = None` stays `None` for live and
   upcoming items (callers map it to the Piped `-1` convention).

8. `SABR inputs`: the player response now exposes everything a SABR client
   needs. `StreamingData` gained `server_abr_streaming_url` (the signed
   `serverAbrStreamingUrl` googlevideo endpoint) and `PlayerConfig` gained
   `media_common_config.media_ustreamer_request_config.
   videoPlaybackUstreamerConfig` (a base64url blob); both are copied onto
   `VideoPlayer` as `Option<String>`. Per format, `Format` gained
   `last_modified` (string, microseconds since epoch) and `xtags`, copied
   onto `VideoStream`/`AudioStream` as `last_modified` / `xtags` (falling
   back to the URL `xtags` query parameter rustypipe already decodes). All
   new response and model fields are `#[serde(default)]` so storage cached
   by an older rustypipe still deserializes. Both `VideoPlayer` fields are
   signed, session-bound secrets: never log them, and rustpiped strips them
   from its public Piped JSON. Parsing is tested against
   `testfiles/player/sabr_fields_redacted.json` (redacted capture, 2026-11-30;
   `audioTrack`/`xtags` added by hand because the captured video is
   single-audio). Side fix: `src/client/response/video_item.rs`'s test module
   now imports the `pub(crate)` badge/view-model types explicitly — without
   it the vendored crate's own `cargo test --lib` did not compile.

9. `Innertube client identity`: `client::innertube_client_identity(ClientType)`
   (and the `InnertubeClientIdentity` struct) expose the exact
   `context.client` values (name, numeric `clientName` id, version, OS name
   and version, device model) and user agent that a player request sends
   for that client type, so side protocols echoing a player response (SABR)
   present the same identity as the producing client instead of keeping
   private copies. `RustyPipeQuery::user_agent` now delegates its
   constant-derived branches to the same source. Additive only.

10. `player-JS solver` (yt-sabr-4c, 2026-12-06, owner-approved): the regex
   deobfuscator no longer matched YouTube's player ("could not extract sig
   fn name"), which blocked every web-family client. `DeobfData::extract_fns`
   now runs the vendored yt-dlp-ejs solver (`../yt-dlp-ejs/`, see its
   README) in QuickJS on its own 32 MiB-stack thread (via `spawn_blocking`,
   tokio `rt` feature added) and caches its preprocessed player in
   `sig_fn` (defines `deobf_sig` + `deobf_nsig`; `nsig_fn` stays empty);
   the result is verified once before caching. The old regex extractors and
   their tests were removed. `rquickjs` 0.9.0 → 0.15.0 (the 0.9 engine took
   517 s per player in the solver, 0.15 about 5 s). Also in
   `client/player.rs`: a response with `serverAbrStreamingUrl` and URL-less
   formats is complete (no "no adaptive stream URLs" retry) and keeps those
   formats with an empty URL (`StreamsMapper::sabr_only`), and the SABR
   URL's `n` parameter gets the same transform as a format URL's
   (`StreamsMapper::map_sabr_url`; untransformed it answers 403).

11. `per-call credentials` (yt-patch-1, 2026-12-06): upstream keeps ONE
   login (cookie or OAuth token) per client, so one user's cookie would be
   every user's. New public `client::UserAuthCookie` (caller-owned cookie;
   `new` from a `Cookie` header value, `from_cookie_txt` from a Netscape
   file; serde-transparent so a resolved cookie can be stored; `Debug`
   shows only the length) and `RustyPipeQuery::user_auth_cookie(&cookie)`.
   While a query carries one, web-client requests use it (cookie +
   SAPISIDHASH + session headers) whenever auth is on for the query, and
   NO client-wide credential is ever used: `auth_enabled` /
   `auth_enabled_clients` report web clients only, an authenticated TV
   request fails with `NoLogin` instead of sending the client-wide OAuth
   token, and the PO-token identity is the cookie's own datasync ID.
   `RustyPipe::user_auth_resolve_cookie` resolves its session headers (one
   request to youtube.com; fails when YouTube does not see a login).
   Nothing about it is cached or written to storage. Existing calls behave
   as before (`auth_cookie_override` is `None` by default). Offline tests
   in `client::tests` (`per_call_*`, `client_wide_cookie_*`,
   `user_auth_cookie_debug_and_validation`) build real requests with
   pre-seeded client versions and inspect the headers.
   (12-08) `UserAuthCookie::datasync_id()` returns the resolved login's
   full datasync ID (`user||` or `channel||user`) so rustpiped can mint the
   signed-in session's PO token for SABR.

12. `shared solver` (2026-12-06): every web-client player request built a
   fresh QuickJS runtime and re-evaluated the 4+ MB preprocessed player
   (0.3-0.8 s of CPU, synchronously on the async thread mapping the
   response). `Deobfuscator::shared` keeps one evaluated solver per player
   (keyed by js_url, sts, code lengths and a hash of the code) in a
   process-wide slot and hands out `Arc`s; `StreamsMapper` holds an
   `Arc<Deobfuscator>`. rquickjs gains its `parallel` feature (Send + Sync
   contexts that lock the runtime per call; no new crate — it only enables
   tokio's multi-thread runtime, already in the tree). Test:
   `t_shared_deobfuscator_is_reused_per_player`.

13. `clip urls` (clips-1, 2026-12-06): `navigation/resolve_url` answers a
   `/clip/<id>` URL with a WATCH endpoint (the clipped video), which the
   resolver rejected ("No browse ID"). `ResolvedUrl::map_response` now maps
   a watch endpoint to `UrlTarget::Video` (with its start time). Used by
   rustpiped's `GET /clips/{id}`; live tests in
   `crates/extractor/tests/live_clips.rs`.

   Restored 2026-12-11 (lib-6): the `VideoItem` literal in `map_lockup` had
   gone back to `is_live: false` / `is_upcoming: false`, dropping the badge
   evidence (lost in a merge); channel Live tabs never marked live streams.
   `net_channel_live_tab_marks_live_streams` fails without the fix.

14. `members-only badge` (lib-2, 2026-12-11): `VideoItem.is_members_only`
   (`#[serde(default)]`), set from `BADGE_STYLE_TYPE_MEMBERS_ONLY` on a
   `videoRenderer`'s badges and from `badgeViewModel.badgeStyle ==
   "BADGE_MEMBERS_ONLY"` on lockup metadata rows (the shapes NewPipeExtractor
   and yt-dlp read; "members first" videos carry the same badge). Unit tests
   in `video_item.rs` (`lockup_members_only_badge_is_read`,
   `video_renderer_members_only_badge_is_read`).

15. `metadata part keys` (ux-1, 2026-12-20): `MetadataPart` was an
   externally tagged enum, so a part with sibling keys next to `text`
   (`enableTruncation` on the channel handle, `accessibilityLabel` on the
   subscriber count) failed to parse and `VecSkipError` dropped it. The
   channel header then read `[[], ["407 videos"]]` and reported the video
   count as subscribers. The part now deserializes through
   `MetadataPartFields` (`text` or `avatarStack`, other keys ignored).
   Covered by `net_channel_subscriber_count_is_not_the_video_count`
   in `crates/extractor/tests/live_channel.rs`.

16. `collaboration owner` (ux-1, 2026-12-20): on a collaboration video the
   `videoOwnerRenderer` has no `title`/`thumbnail`, only an
   `attributedTitle` ("A and B", whose tap dialog lists each collaborator)
   and an `avatarStack`. The renderer failed to parse, so the watch page
   ended in `InvalidData("could not find secondary_info")`. `title` and
   `thumbnail` are now optional; without a title the owner is the whole
   `attributedTitle` text linked to the first collaborator's channel, and
   the avatar is the first of the stack. Covered by
   `net_streams_collaboration_video_names_its_uploader` in
   `crates/extractor/tests/live_streams.rs`.
17. `channel video stats row` (ux-4, 2026-12-20): on a channel's own
   Videos tab the `lockupViewModel` has a single metadata row ("8.6M views
   · 5 days ago"; the channel is implicit). It was read as the channel row,
   leaving views and date empty. A single row whose first part parses as a
   count is now the stats row, and the page's channel fills in. Covered by
   `net_channel_uploads_have_views_and_dates` in
   `crates/extractor/tests/live_channel.rs`.
18. `shorts lockup fields` (ux-4, 2026-12-20): `shortsLockupViewModel` lost
   `thumbnail` (now `thumbnailViewModel.thumbnailViewModel.image`) and
   `overlayMetadata.secondaryText` (now `secondRow.metadataParts`). Every
   item failed to parse, so the Shorts tab was empty. Both forms are read.
   Covered by `net_channel_shorts_tab_lists_shorts` in
   `crates/extractor/tests/live_channel.rs`.
19. `visionos client` (fix-2, 2026-12-21): new `ClientType::VisionOs`
   (Innertube `VISIONOS`, clientName 101, version 1.02, the values
   YouTube.js uses) on `www.youtube.com/youtubei/v1`, with plain stream
   URLs (no deobfuscation). YouTube now serves `IOS` stream URLs for only
   about the first minute without a PO token; `VISIONOS` URLs serve the
   whole file. `ClientInfo` gains `deviceMake`; `platform` is left out
   when empty (YouTube rejects `""`; every older client sets one).
   Covered by `net_plain_stream_urls_serve_the_whole_file` in
   `crates/extractor/tests/live_streams_ranges.rs`.
20. `audio size optional` (fix-2, 2026-12-21): an audio format without
   `contentLength` failed the whole player response ("no audio content
   length"); seen on an hour-long video from every client. The size is now
   0 with a warning; players use the index range.
21. `browser-like WEB requests` (sabr-web-6, 2026-12-25): every desktop
   WEB request presents one browser (`BrowserProfile`, stated by Renard's
   session keeper from its Chromium via `set_browser_profile`; default:
   Chrome 159 on Linux from capture 2026-12-24). The request carries the
   browser's header set (client hints, `device-memory`, `sec-fetch-*`,
   `X-Goog-Visitor-Id`, `X-Origin`, `X-Youtube-Bootstrap-Logged-In`, one
   `Cookie` header), the browser's `Authorization` (one hash per API
   cookie, covering the login's user id, `_u`), its `context.client`
   (screen, window, time zone, browser name and version, in its field
   order) and, for the player, its playback context. Not copied: the
   gzipped request body (no compression crate in rustypipe) and the page's
   own context values (`configInfo`, `deviceExperimentId`, `rolloutToken`,
   `remoteHost`).
22. `playback reports` (yt-watch-reports, 2026-12-27): the player response's
   `playbackTracking.videostatsPlaybackUrl` / `videostatsWatchtimeUrl` base
   URLs are kept as `VideoPlayer.playback_tracking` (with a fresh content
   playback nonce; `Debug` redacted; dropped unless both are present), and
   `RustyPipeQuery::send_playback_report` sends one report: a GET from the
   `BrowserProfile` browser with the query's login cookie, only to
   `https://*.youtube.com`, adding the page's identity parameters (`c`,
   `cver`, `cplayer`, `cbr`, `cbrver`, `cos`, `cplatform`, `hl`, `cr`) the
   URL lacks; its errors never carry the URL. yt-dlp's "mark watched" uses
   the same two URLs as plain GETs.
23. `get_watch` (yt-get-watch, 2026-12-27): `RustyPipeQuery::get_watch`
   fetches a video's player and watch-next data in one desktop WEB
   `/youtubei/v1/get_watch` request, as the browser does for every video it
   navigates to (capture 2026-12-27: its watch page never calls `player`;
   the 12-24 `player` calls were hover previews). Body `{context,
   playerRequest, watchNextRequest}` in the browser's field order (no
   `params`, which comes from the clicked link; `racyCheckOk`/
   `contentCheckOk` true); the answer, a JSON array of parts, maps through
   the existing `Player` and `VideoDetails` mappers.
   `get_watch_request_layout` returns the body text for layout tests. Not
   copied: the gzipped body (no compression crate in rustypipe).

The workspace `Cargo.toml` maps `rustypipe` to this path via
`[patch.crates-io]`; `vendor/` is excluded from the workspace.

Upstream: https://crates.io/crates/rustypipe (0.11.4) /
https://github.com/BinJip/rustypipe

Changed files (vs. registry 0.11.4):
- `src/client/playlist.rs` — tolerant itemSectionRenderer/playlistVideoListRenderer
  mapping, `n_videos` from `n_videos_txt` when items are empty, and a
  fallback continuation request in `RustyPipeQuery::playlist` (NewPipe's
  approach).
- `src/client/channel.rs` — `ChannelTab::Playlists` serde rename string only.
- `src/client/response/mod.rs` — minimal `ContinuationItemViewModel` struct chain
  (`continuationCommand > innertubeCommand > continuationCommand > token`);
  `ImageViewOverlay` badge shapes optional + new
  `ThumbnailBottomOverlayViewModel`/`ThumbnailBadgeViewModel` chain
  (lockup item durations, see patch 7).
- `src/client/response/video_item.rs` — new `YouTubeListItem::ContinuationItemViewModel`
  variant and mapper arms setting the continuation token in the same way as
  `ContinuationItemRenderer`; `map_lockup` duration/live/upcoming from badge
  overlays via `overlay_badges`/`lockup_overlay_info` (lockup item durations,
  see patch 7); test module imports the `pub(crate)` badge types so the
  vendored lib tests compile (see patch 8).
- `src/model/frameset.rs` — lint fix only (no behaviour change): explicit
  `FramesetUrls<'_>` return lifetime so the new rustc
  `mismatched_lifetime_syntaxes` warning does not fail `clippy -D warnings`.
- `src/client/response/video_details.rs` — new
  `CommentAuthor.avatar_thumbnail_url` field (comment avatar fallback).
- `src/client/video_details.rs` — comment avatar fallback: when
  `commentEntityPayload.avatar.image` is empty, use
  `author.avatarThumbnailUrl` (one-element list, width = height = the `=s`
  size from the URL).
- `src/lib.rs` — `#![allow(warnings)]` (lint-only, see patch 5).
- `src/model/mod.rs` — `AlbumItem.playlist_id: Option<String>` field
  (music album playlist ID, see patch 6).
- `src/client/response/music_item.rs` — `ListMusicItem.overlay` field plus
  `MusicItemOverlay`/`MusicItemOverlayRenderer`/`MusicItemOverlayContent`/
  `MusicPlayButtonRenderer`/`PlayNavigationEndpoint` struct chain
  (reusing existing `WatchPlaylistEndpoint`); the search album branch fills
  `AlbumItem.playlist_id`, the two album-page sites set `None` (see patch 6).
- `src/client/response/player.rs` — `StreamingData.server_abr_streaming_url`,
  `Format.last_modified`/`Format.xtags`, `PlayerConfig.media_common_config`
  plus the `MediaCommonConfig`/`MediaUstreamerRequestConfig` structs
  (SABR inputs, see patch 8).
- `src/client/player.rs` — `map_response` fills `VideoPlayer.server_abr_streaming_url`
  and `video_playback_ustreamer_config`; `map_video_stream`/`map_audio_stream`
  fill `last_modified`/`xtags`; new `sabr_tests` module with the redacted
  fixture test (present and absent cases, see patch 8).
- `src/model/mod.rs` — `VideoPlayer.server_abr_streaming_url`/
  `video_playback_ustreamer_config` and `VideoStream`/`AudioStream`
  `last_modified`/`xtags` fields (SABR inputs, see patch 8).
- `testfiles/player/sabr_fields_redacted.json` — redacted anonymous `IOS`
  player response used by the patch 8 tests (not in registry 0.11.4).

Both patches should go upstream to rustypipe later; delete this vendored copy
once a release contains them.
- `src/deobfuscate.rs`, `src/client/player.rs`, `Cargo.toml` — patch 10.
- `src/client/mod.rs`, `src/client/player.rs` — patch 11 (`UserAuthCookie`,
  `RustyPipeQuery::user_auth_cookie`, `RustyPipe::user_auth_resolve_cookie`,
  per-query cookie in `request_builder`/`auth_enabled*`, PO-token datasync
  ID via `RustyPipeQuery::auth_datasync_id`; offline tests).
- `src/deobfuscate.rs`, `src/client/player.rs`, `Cargo.toml` — patch 12
  (shared solver, rquickjs `parallel`).
- `src/client/url_resolver.rs` — patch 13 (watch endpoints from
  `navigation/resolve_url`).
- `src/client/response/video_item.rs`, `src/client/response/mod.rs`,
  `src/model/mod.rs` — patch 14 (members-only badge, `PhMetadataRow.badges`).
- `src/client/response/mod.rs` — patch 15 (`MetadataPartFields`).
- `src/client/response/video_details.rs`, `src/client/video_details.rs` — patch 16
  (`collab_owner`, `collab_avatar`).
- `src/client/response/video_item.rs` — patches 17 (single stats row in
  `LockupContentTypeVideo`) and 18 (`ShortsThumbnailWrap`, `second_row`).
- `src/client/player.rs` — patch 20 (`map_audio_stream` size).
- `src/client/mod.rs` — patch 19 (`ClientType::VisionOs`, its identity,
  context and request builder; `ClientInfo.device_make`; empty `platform`
  skipped).
- `src/client/browser.rs` (new), `src/client/mod.rs`, `src/client/player.rs`
  — patch 21 (`BrowserProfile`, `desktop_request_builder`, `ContextClient`,
  `MapRespOptions.page`, the player's browser playback context; context
  and request field order as the browser's; tests).
- `src/client/response/player.rs`, `src/model/mod.rs`, `src/client/player.rs`,
  `src/client/mod.rs` — patch 22 (`PlaybackTracking`,
  `VideoPlayer.playback_tracking`, `RustyPipeQuery::send_playback_report`).
- `src/client/response/player.rs`, `src/client/player.rs`, `src/client/mod.rs`
  — patch 23 (`GetWatch`, `RustyPipeQuery::get_watch`,
  `get_watch_request_layout`).
