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
  (`continuationCommand > innertubeCommand > continuationCommand > token`).
- `src/client/response/video_item.rs` — new `YouTubeListItem::ContinuationItemViewModel`
  variant and mapper arms setting the continuation token in the same way as
  `ContinuationItemRenderer`.

Both patches should go upstream to rustypipe later; delete this vendored copy
once a release contains them.
