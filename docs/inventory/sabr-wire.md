# SABR wire codec inventory (yt-sabr-1)

The `sabr` crate (`crates/sabr`) is the pure wire layer for YouTube SABR:
UMP framing, a minimal protobuf codec and the message layouts. Facts, one
per line. No network code lives here (the session driver is yt-sabr-2).

## Sources of truth for the tables below
- **googlevideo@5.0.1** (npm, YouTube's own generated protobuf JS +
  `ump_part_id`; cached during yt-research-1 under `.agent-tmp/gv/`):
  marks every row it confirms as **V** (verified).
- **PipePipeExtractor** `services/youtube/sabr/SabrProto.java`
  (GPL-3.0, read-only reference): used as a cross-check and the only
  source for two fields (marked **U**, UNVERIFIED).
- Layout re-derived in original Rust; nothing was copied from Java
  (see `crates/sabr/NOTICE`).

## UMP framing (`ump.rs`)
- Stream = parts: `[type: compact-int][payload size: compact-int][payload]`.
- Compact int (NOT protobuf varint), read rules by first byte:
  `<128`: value; `<192`: `(b&0x3F) + 64 × 1 byte`; `<224`:
  `(b&0x1F) + 32 × 2 LE bytes`; `<240`: `(b&0x0F) + 16 × 3 LE bytes`;
  else `1 + 4 LE bytes` (low nibble of the first byte ignored).
  Writer emits the smallest form. Max supported value
  `MAX_COMPACT_INT_VALUE = 1 + u32::MAX = 4_294_967_296`.
- Size caps: `MAX_PART_PAYLOAD_BYTES = 64 MiB` per part (reader default,
  `with_limit()` to override); checked from the header BEFORE the payload
  is buffered; buffer bound `limit + 10` bytes catches never-completing
  parts (`UmpError::BufferLimitExceeded`).
- `UmpReader`: `feed(&[u8])` (any chunking) → `next_part()` (None = need
  more bytes) → `finish()` (typed `Truncated` on a trailing partial part).
  Errors are terminal: discard the reader after one.
- Proto caps (`proto.rs`): `MAX_LENGTH_DELIMITED_BYTES = 8 MiB`,
  `MAX_NESTING_DEPTH = 8` (via `Reader::enter`), varints ≤ 10 bytes,
  field numbers `1 ..< 1<<29`, wire types 3/4 (groups) rejected.

## Part types (V — googlevideo `ump_part_id`)
| name | number | handled by `classify` as |
|---|---|---|
| MEDIA_HEADER | 20 | `SabrMediaHeader` |
| MEDIA | 21 | `Media { header_id, bytes }` (1-byte id prefix) |
| MEDIA_END | 22 | `MediaEnd` |
| LIVE_METADATA | 31 | raw pass-through |
| NEXT_REQUEST_POLICY | 35 | `NextRequestPolicy` |
| FORMAT_INITIALIZATION_METADATA | 42 | `FormatInitializationMetadata` |
| SABR_REDIRECT | 43 | `SabrRedirect` |
| SABR_ERROR | 44 | `SabrError` |
| RELOAD_PLAYER_RESPONSE | 46 | `ReloadPlayerResponse` (marker) |
| SABR_CONTEXT_UPDATE | 57 | raw pass-through (not parsed yet) |
| STREAM_PROTECTION_STATUS | 58 | `StreamProtectionStatus` |
Unknown numbers pass through as `DecodedPart::Unknown` — never an error.

## Request: `VideoPlaybackAbrRequest` (V; PipePipe agrees on every row)
| field | number | type |
|---|---|---|
| clientAbrState | 1 | msg |
| initializationFormatIds | 2 | repeated FormatId |
| bufferedRanges | 3 | repeated BufferedRange |
| mediaStartTimeMs | 4 | int64 |
| videoPlaybackUstreamerConfig | 5 | bytes (echoed base64url-decoded blob) |
| selectedAudioFormatIds | 16 | repeated FormatId |
| selectedVideoFormatIds | 17 | repeated FormatId |
| selectedCaptionFormatIds | 18 | repeated FormatId |
| streamerContext | 19 | msg |
| lastVideoItag | 22 | int32 |
| lastAudioItag | 23 | int32 |
(The research doc's "clientAbrState f?" is f1; "preferred audio/video
format ids" are the repeated selected*FormatIds 16/17; buffered ranges are
request-level f3, NOT inside clientAbrState.)

## `FormatId` (V + PipePipe): itag f1 int32, lastModified f2 uint64, xtags f3 string.

## `StreamerContext` (V + PipePipe)
clientInfo f1 msg · poToken f2 bytes · playbackCookie f3 bytes ·
sabrContexts f5 repeated msg{type f1 int32, value f2 bytes} ·
unsentSabrContextTypes f6 repeated int32.
`ClientInfo` (V): hl f1 · deviceMake f12 · deviceModel f13 · clientName
f16 int32 · clientVersion f17 · osName f18 · osVersion f19.

## `ClientAbrState` (V unless marked; f74/75 = U, PipePipe only)
viewportWidth f18 i32 · viewportHeight f19 i32 · bandwidthEstimate f23 i64 ·
playerTimeMs f28 i64 · visibility f34 i32 (1=visible) · playbackRate f35
float (wire 5) · enabledTrackTypesBitfield f40 i32 · drcEnabled f46 bool ·
audioTrackId f69 string · **UNVERIFIED** byteBudgetAudio f74 i64 ·
**UNVERIFIED** byteBudgetVideo f75 i64 (both PipePipe-only; harmless to
omit — fields we never set are never sent).

## `BufferedRange` (V + PipePipe)
formatId f1 msg · startTimeMs f2 i64 · durationMs f3 i64 ·
startSegmentIndex f4 i32 · endSegmentIndex f5 i32.

## Response payloads (all V)
- `SabrMediaHeader`: headerId f1 u32 · videoId f2 str · itag f3 i32 ·
  lmt f4 u64 · xtags f5 str · segmentByteRangeStart f6 i64 ·
  compressionType f7 i32 · isInitializationSegment f8 bool ·
  segmentNum f9 i32 · bitrateBps f10 i64 · startMs f11 i64 ·
  durationMs f12 i64. (Extra googlevideo fields f14–f18 not modelled.)
- `NextRequestPolicy`: backoffTimeMs f4 i32 · playbackCookie f7 bytes
  (readahead hints f1/f2/f5/f6 and videoId f8 ignored).
- `StreamProtectionStatus`: status f1 i32 (1 ok, 2 attestation pending,
  3 protected) · maxRetries f2 i32.
- `SabrRedirect`: url f1 string.
- `SabrError`: type f1 string · code f2 i32.
- `FormatInitializationMetadata`: videoId f1 str · formatId f2 msg ·
  endTimeMs f3 i64 (present only when the server states an end) ·
  endSegmentNum f4 i64 (same) · mimeType f5 str (initSegmentRange f6 /
  indexRange f7 sub-messages not modelled).

## NOT implemented yet (deliberately, yt-sabr-1 scope)
- Session state machine, long-polling, redirect/backoff policy: yt-sabr-2.
- `SABR_CONTEXT_UPDATE` and `LIVE_METADATA` payload parsing (raw pass-through).
- sidx/segment-index parsers (`SabrMp4SegmentIndexParser` equivalents) —
  needed for seeks from init-range data, yt-sabr-2/3.
- Onesie/encrypted media parts, crypto params.
- DASH/proxy serving: yt-sabr-3.

## Where the session inputs come from (yt-patch-2)
- `serverAbrStreamingUrl` and `videoPlaybackUstreamerConfig` arrive on the
  innertube player response and are exposed by the vendored rustypipe
  (patch 8) as `VideoPlayer.server_abr_streaming_url` /
  `.video_playback_ustreamer_config`; the extractor copies them onto
  `model::streams::Streams` (same names).
- Both are signed, session-bound secrets: `serde(skip)` keeps them out of
  the Piped JSON; never log them, never put them in error messages.
- Per-format `itag`, `lastModified`, `xtags`, `initRange`/`indexRange` and
  `mimeType` reach `PipedStream` (`last_modified`/`xtags` added by
  yt-patch-2, also `serde(skip)`); ranges/mime/itag/bitrate already existed.
- Verified 2026-11-30: anonymous `Ios` client returns both inputs for
  regular videos (`net_sabr_inputs_exposed_by_extractor` prints the
  producing client).

## Session driver (yt-sabr-2)

`crates/sabr/src/session.rs` + `transport.rs` drive one SABR session per
video (library only; no routes exist yet). Non-obvious behaviour:

- `SabrStartInput::new(url, ustreamer_config, formats)` validates once.
  **The caller must build it from a FRESH, uncached player response**: the
  URL and config are `serde(skip)` fields, so any cached or serialized
  copy has them empty and the input is rejected.
- `SabrClientIdentity` carries `internal_client_name`/`internal_client_version`
  as plain i32/String. The numbers behind `ios()` (3) and `mweb()` (5) are
  **UNVERIFIED against InnerTube** (inferred from PipePipe constants); fix
  them from a real player response if a live probe disagrees.
- Seek is applied at the loop top and also interrupts a live body via
  `select!` on the control watch; a seek always restarts the stream (a
  non-idempotent POST cannot resume at an offset) and re-requests the
  initialization segment (delivered at most once per format).
- Backoff: `backoff_ms` from `ServerPolicyPart` is honoured with an
  interruptible sleep; values above `MAX_BACKOFF_MS` (30 s) are treated as
  hostile and end the session with `InvalidInput`.
- `RotateLinkPart` ends the response and replaces the URL, keeping OUR
  query params (the link's own query is discarded — its signature lives in
  the path). `MAX_CONSECUTIVE_REDIRECTS_WITHOUT_MEDIA` = 3 responses with
  no media part end the session with `RedirectLoop`.
- `ProtectionPart` ends the session immediately (`Protection { status }`;
  401/403 mean "no PO token") — retrying cannot help.
- Media parts carry no id: the segment id is taken from the UMP header's
  `media_id`, falling back to the single open media part when the header
  omits it; header ids that match no open part are ignored.
- Session errors are `session::SabrError`, re-exported at the crate root as
  `SabrSessionError` (`sabron::messages::SabrError` is the UMP status enum
  and owns the short name). `terminal_error() == None` after the channel
  closes means the stream ended cleanly (`EndOfStream` or input rejected).
- `transport::IdleTimeoutStream` enforces `SEGMENT_IDLE_TIMEOUT` (30 s) per
  chunk and maps the deadline to `TransportError::Timeout`; the driver
  turns a stalled stream into `SabrSessionError::Stalled`.

## Random-access stream layer (yt-sabr-3a)

`stream.rs` wraps the session driver into a random-access cache:
`SabrStream::open(SabrStartInput, transport, StreamLimits)` starts one
pump task (the ONLY reader of the `SabrSession`) that feeds a bounded
cache; callers fetch by `(format, sequence)` with `get_init` /
`get_segment`. Library only — no routes, manifest or proxy yet.

- **Timeline without sidx**: segment boundaries come from the
  `startMs`/`durationMs` the driver reports on each media header as it
  arrives. There is deliberately **no MP4 `sidx` box parser**: YouTube
  pushes the header for every segment before its bytes, so the timeline
  builds itself with zero extra requests and zero MP4 parsing; a DASH
  manifest (3b) can emit SegmentTemplate with explicit `<SegmentTimeline>`
  or a `SegmentURL` list straight from `FormatDescription::timeline`.
- **Sequence numbers**: the header's `sequenceNumber` when present,
  otherwise "one past the highest known" per format.
- **Init segments**: arrive as UMP media with `isInitializationSegment`
  and are cached per format, outside the LRU and never evicted. When a
  format streams ≥ 2 media segments with no init (`MEDIA_WITHOUT_INIT_
  BEFORE_UNAVAILABLE` = 2), `get_init` reports `InitUnavailable` — that
  is YouTube's real behavior: init comes from the format's `url` via a
  plain range GET, which only 3b can do.
- **Seek policy** (`StreamLimits`, all named): estimate for a missing
  segment = anchor row start + (target − anchor sequence) × duration.
  Target behind the current push position, or farther ahead than
  `forward_drive_limit` (default 60 s) past it → `session.seek(estimate)`;
  otherwise just wait for the push. Seeks into one format are spaced by
  `min_seek_distance` (default 1 s) while an earlier seek has shown no
  effect. A seek interrupts the live body and POSTs again (the driver
  cannot resume at an offset).
- **Cache**: `max_cached_bytes` (default 64 MiB) with a global LRU over
  `(format, sequence)`; eviction keeps timeline rows (`byte_len` → None)
  so estimates survive. `max_segment_bytes` (default 16 MiB, must be
  < the cache cap): an oversized segment ends the stream as
  `SessionFailed(SabrSessionError::SegmentTooLarge)`. `open` rejects
  nonsense limits (`InvalidInput`) instead of livelocking.
- **Waiting**: each `get_*` gets `request_wait` (default 15 s) and waits
  on a `Notify` fed by the pump; a miss with the session alive returns
  `Timeout`, never a partial answer.
- **Errors** (`StreamError`): `NotFound` (unknown format, negative or
  past-`endSegmentNum` sequence, clean session end), `Timeout`,
  `Protected { status, max_retries }` (PO-token wall — yt-sabr-4),
  `SessionFailed(SabrSessionError)` (transport/protection/oversized),
  `InitUnavailable`. Terminal causes outrank cache state: a dead session
  answers every call with the mapped error.
- **Table** (`SabrStreamTable<K: SabrStreamKey>`): single-flight
  `get_or_open` (one factory run per key), caps `max_streams_total`
  (default 16) and `max_streams_per_user` (default 4, via
  `SabrStreamKey::owner`), `sweep(now)` drops streams idle for
  `TableLimits::idle_timeout` (default 120 s), `close(key)`/`get`/`len`.
- **Secrecy**: the stream layer never holds more secret material than the
  session itself (URL/config live only in the driver); `Debug` of
  `SabrStream`/`SabrStreamTable` prints counters only, and no error or
  log line carries URLs, tokens or segment bytes.
- **What yt-sabr-3b must do**: build the DASH manifest from
  `FormatDescription` (timeline → SegmentTemplate/SegmentURL), serve
  segment fetches through `get_segment`/`get_init`, and fall back to a
  range GET on the format init URL when `get_init` says
  `InitUnavailable`; keep one table per server and call `sweep` from a
  job loop.
