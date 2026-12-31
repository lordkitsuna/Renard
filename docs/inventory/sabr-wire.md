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
  query params (the link's own query is discarded). CORRECTED 12-24: a
  live WEB redirect carried its signature and routing in the query (`sig`,
  `lsig`, `redirect_counter`, `cms_redirect`, `mn`/`ms`, ...) plus our
  echoed `cpn`/`cver`/`alr`; the request with the old query got HTTP 400.
  WEB sessions now keep the target's query (`redirect_target`); IOS/MWEB
  still use this rule. `MAX_CONSECUTIVE_REDIRECTS_WITHOUT_MEDIA` = 3 responses with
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
- **Partial segments** (decisions-d3, caps raised in sabr-4k-cap):
  media headers carry a one-byte id, so a hostile server can hold 256
  segments open at once, each up to `MAX_SEGMENT_DATA_BYTES` (48 MiB):
  about 12 GiB per session. All open segments together are capped
  (`StreamLimits::max_assembling_bytes`,
  `SabrSession::start_with_assembly_cap`, default
  `DEFAULT_MAX_ASSEMBLING_BYTES` = 96 MiB, two maximal segments); a
  media part past it ends the session as `SegmentTooLarge`, the error
  callers already map (502). A header's size hint
  (`segment_length_bytes`) reserves only what the cap still allows.
  Sizes we have: segments are 5.24 s (sidx, below); 243 (VP9 360p) seq 1
  was 131 920 B live; the 1080p60 player fixture (rustypipe
  `testfiles/player`, itag 299) peaks at 4.19 Mbit/s, ~2.7 MB a segment.
  Live 12-31, 2160p AV1 (401) on one video: segment 25 was 11 451 911 B,
  and a later one passed the old 16 MiB cap (inferred from the error;
  the size was not logged), so every session for that
  video ended at the same point (`session:segment_too_large`) and the
  player could not get past it. 48 MiB is about 73 Mbit/s over 5.24 s.
  YouTube keeps one segment per pushed format open (video + audio, a
  third during a quality ramp such as 243 → 271), and real 1080p traffic
  stays under ~6 MB open. Worst case per stream: 96 MiB cache + 96 MiB
  open, about 3 GiB for a full table of 16; real traffic holds the open
  part far below its cap.
- **PO-token mint timeout** (decisions-d3): the web-1 refresh awaits the
  mint before the next request; a mint taking longer than `MINT_TIMEOUT`
  (20 s, twice botguard's own `BOTGUARD_CALL_TIMEOUT` of 10 s) counts as
  a failed mint: the request goes out with the old token.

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
- **Cache**: `max_cached_bytes` (default 96 MiB; 64 MiB before
  sabr-4k-cap) with a global LRU over
  `(format, sequence)`; eviction keeps timeline rows (`byte_len` → None)
  so estimates survive; each row also keeps its stream length
  (`stream_len`) through eviction, for the byte-anchor walk. Until
  decisions-d3 eviction cleared the only size, and a segment anchored
  past an evicted row (seek forward, evict, seek back) fell back to
  YouTube's own number (`1005` instead of `5`), where no player asks.
  Anchors are kept sorted by offset, one per offset. `max_segment_bytes`
  (default 48 MiB, must be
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
  `SabrStreamKey::owner`), and `max_guest_streams` (default 4, not a config
  key): keys with `SabrStreamKey::is_guest` (the api's `anon-` owners,
  callers who are not signed in) hold at most that many together, so the
  rest stays for members; a guest past it gets `TooManyStreams`, the
  full-table answer (503). `sweep(now)` drops streams idle for
  `TableLimits::idle_timeout` (default 120 s), `close(key)`/`get`/`len`.
- **Secrecy**: the stream layer never holds more secret material than the
  session itself (URL/config live only in the driver); `Debug` of
  `SabrStream`/`SabrStreamTable` prints counters only, and no error or
  log line carries URLs, tokens or segment bytes.

## HTTP serving layer (yt-sabr-3b, as built)

`crates/api/src/sabr_serve.rs` (state), `sabr_proxy.rs` (segment routes),
`sabr_manifest.rs` (MPD) plus the SABR branch of `dash_manifest.rs` and
the `dash` field of `streams.rs`.

- **State** (`SabrServe`, one per server, in `ApiState.sabr`): the
  `SabrStreamTable<SabrKey>` from 3a plus a sid registry. Owner key:
  `"u{user uuid}"` when a session cookie authenticates, else
  `"anon-{bucket}"` — the requester's IPv4 /24 or IPv6 /64 network, or
  `anon-unknown` when the address is unknown (nginx must set
  `X-Forwarded-For` for bucketing to mean anything). A `spawn_sweep()`
  job calls `sweep()` every `SABR_SWEEP_PERIOD` (60 s); it drops idle
  table streams, their sids and their init-fallback entries.
  A paused player therefore loses its session after 2-3 minutes; on
  resume its segments answer 404, and `player.js` reloads the same
  manifest at the paused position, which opens a fresh session
  (fix-pause-resume).
- **sid**: 64 hex chars from `auth::new_token()`; one sid per (owner,
  video) is reused across manifests. Unknown, expired or
  wrong-owner sids answer an identical 404 — no enumeration signal.
  The access log masks the whole `/proxy/sabr/` prefix.
- **Signed URLs** (`sabr_proxy::signed_sabr_url`):
  `{public_url}/proxy/sabr/{sid}/{itag}-{lastModified}/init|{seq}?expire=&qhash=`,
  signed like every other proxy URL (`proxy::query_hash` over the full
  public path + sorted decoded query pairs + secret). TTL
  `SABR_URL_TTL_SECS` (12 h, must cover a whole film since a manifest
  signs all its URLs at once). `verify_signed` additionally *requires*
  `expire` on SABR URLs (plain videoplayback URLs may omit it).
- **Routes**: GET+HEAD `/proxy/sabr/{sid}/{format}/init` and
  `…/{segment}`. Range is answered from the in-memory segment (206/416);
  `Cache-Control: no-store`. Errors: `NotFound`→404, `Timeout`→504,
  `SessionFailed`/`Protected`/`InitUnavailable`→502, table/user full→503
  (+`Retry-After: 5` on the manifest path), handler timeout
  `SABR_HANDLER_TIMEOUT` (20 s)→504. Bodies and logs stay secret-free.
- **Format selection** (`sabr_input_from_streams`): adaptive itags only
  (`itag > SABR_MIN_ADAPTIVE_ITAG = 18`; progressive formats stall a
  SABR session — measured live), video-only first, then highest bitrate,
  capped at `SABR_MAX_REQUESTED_VIDEO_FORMATS` /
  `SABR_MAX_REQUESTED_AUDIO_FORMATS` (3/2 at first, 16/5 now). Requesting
  the player response's whole ~27-format list made YouTube deliver
  nothing live. Over the cap the pick is round-robin over heights
  (sabr-ladder-1), so extra codecs go before whole rungs.
- **Manifest** (`build_sabr_mpd`, static-on-demand MPD, `type="static"`):
  one video + one audio `AdaptationSet`, one `Representation` per
  described format that has an init and ≥1 measured segment;
  `SegmentList` with one explicit signed `<SegmentURL>` per segment
  (`$Number$` templates are impossible: substituting the number breaks
  the per-URL signature). Segment durations use ONE rule:
  `duration_ms` from the media header when > 0, else the start-time
  delta to the next segment; unmeasured tail extrapolated at the last
  measured duration up to `Streams.duration`; `SegmentList@duration`
  only when all emitted durations are uniform; per-representation cap
  `SABR_MAX_MANIFEST_SEGMENTS = 1500` (a past-end request 404s, which
  players take as end-of-stream). The manifest handler waits up to
  `SABR_MANIFEST_WAIT` (8 s, polling every `SABR_MANIFEST_POLL` 250 ms;
  past the end of an announced wait ticket, see "Wait tickets")
  while *driving* the session: a fresh SABR session is passive, so it
  fetches init / segment 0 per format (each once, never past the budget)
  exactly like a player's first requests. `/streams` `dash` field points
  at `/x/dash/{id}.mpd` whenever SABR backs the video (`prefer_sabr`
  config, or a SABR-only video).
- **Init fallback** (`InitFallbacks`, in `sabr_serve.rs`): live YouTube
  streams media for the selected formats but never pushes their init
  segments (`StreamError::InitUnavailable` — measured live, 5/5 formats).
  The adapter therefore keeps the plain upstream URL +
  `init_start-init_end` range of every requested format (from the same
  fresh player response) and range-GETs the init on `InitUnavailable`
  (once per format, cached; `SABR_INIT_FETCH_TIMEOUT` 10 s). A
  `SabrSegmentSource` `formats()` snapshot reports such a format as
  `has_init` — from the HTTP layer's view the init *is* reachable; the
  URLs themselves are never logged and never leave the server.
- **Config** (`[proxy.sabr]`, all optional; `config.example.toml`):
  `prefer` (bool), `max_streams_total`, `max_streams_per_user`,
  `idle_timeout_secs` — defaults are the `sabr` crate's
  `DEFAULT_SABR_TABLE_LIMITS`.

### Live observations (2026-12-01, anonymous mweb session, dQw4w9WgXcQ)

What the HTTP layer saw against real YouTube (non-secret facts only):

- The player response listed 27 adaptive formats; asking the session for
  all of them delivered nothing (no init, almost no media). Capping to
  the top 3 video + 2 audio (bitrate order, no progressive) changed
  nothing decisive.
- No format ever received its init segment via the session (every
  explicit `get_init`: `Timeout` or `InitUnavailable`); the HTTP init
  fallback (`InitFallbacks`) therefore reports those formats reachable,
  but the manifest never got to use it.
- The session pushed exactly one media part each for itag 401 and 140:
  `sequence 1`, `start_ms 0`, `duration_ms 0` — no segment 0, no timing
  metadata, nothing further for 30 s. `get_segment(0)` timed out
  (request_wait 15 s).
- Consequence: no format ever satisfies "init reachable + ≥1 measured
  duration", so the manifest handler has nothing to build and
  `net_sabr_http_end_to_end` fails as "known failing until yt-sabr-3b2
  (live SABR timeline/init)". The next step must fix session-side media
  delivery/seeking (why only a timing-less part of segment 1 is pushed
  for a VOD, and how the reference clients get the full segment flow +
  init through `ustreamerConfig`-driven requests). The routes, signing,
  table, fallback and MPD builder are unit/fixture-tested and stay.


## Live SABR timeline + init push (yt-sabr-3b2, as built)

Evidence: one live PREPARATION capture (`dQw4w9WgXcQ`, anonymous mweb),
redacted to `crates/sabr/testfiles/sabr_capture_prep.ump` (media parts
truncated to `TRUNCATED_MEDIA_BYTES`; the playback cookie and the FIM
`formatStream` blob are dropped at parse time before any write; URLs →
`https://redacted.invalid/redacted`; long base64 runs → `REDACTED-BASE64`)
plus `sabr_capture_active.ump` (the first ACTIVE request's response). The
capture test is `net_sabr_capture` (ignored); the hygiene test
`fixture_files_have_no_secrets` (non-ignored) scans every file in
`testfiles/` for upstream hosts, signed-URL markers and long base64 runs.
Answers verified against the fixture and the googlevideo@5.0.1 protos.

**2a — MediaHeader duration derivation.** The live response carries no
field 12; timing lives in field 15 `timeRange`
(`{startTicks, durationTicks, timescale}`): the init push's header for
video 394 says duration 67,072 ticks at timescale 12800 → ceil = 5240 ms
(exact, 5.24 s segments); audio 139 says 440,320 ticks at timescale
44100 → ceil = 9985 ms; startTicks 0 everywhere. So
`resolved_duration_ms` (field 12 if >0, else `ceil(ticks × 1000 /
timescale)`) and `resolved_start_ms` (floor) are required; this matches
the googlevideo library's `getDerivedSegmentStartMs`/`getDerivedDurationMs`.
(The full-media durations — video sidx total 2,703,872 ticks = 211,240 ms,
audio 9,317,399 ticks → 211,279 ms — come from the sidx, see below.)

**2b — formatInitializationMetadata fields.** Per format push: f6
`initSegmentRange` = `{0, 699}` (inclusive end, per googlevideo `misc.Range`)
= the 700 init bytes (ftyp+moov) of the pushed part; f7 `indexRange` =
`{700, 1187}` = the 488-byte `sidx` box that follows the init inside the
same part. Both ranges are relative to the start of the pushed MEDIA
part's payload. (Audio 139: `{0, 731}` / `{732, 1027}`.) f9 `endTimeTicks` = the push's total byte length (1188),
f10 `endTimeTimescale` = the container's media timescale (12800/44100):
a byte offset in "timescale units", not a time — decoded but unused.
f12 `formatStream` is a long opaque per-format blob (the signed playback
config); it is never stored, logged or written to a fixture.

**2c — does YouTube push init+index in the PREPARATION response?** Yes —
but only for a request that is really a PREPARATION, and only for the
formats **YouTube selects itself**. Two measured conditions
(2026-12-02, live):

- The request must NOT carry `media_start_time_ms`. A request with that
  field set is ACTIVE playback: YouTube then pushes media only, with no
  `FORMAT_INITIALIZATION_METADATA` and no init push (this was the 3b
  "no init via the session" failure — the driver sent the field on every
  request). The known-good captured requests (PREPARATION and follow-up)
  omit the field and both received FIM + init.
- The pushes go to the formats YouTube picks for playback start — the
  LOWEST bitrate of each requested track (fixture: 394 video + 139
  audio; a later response added 160). A request listing only the
  top-bitrate formats therefore gets nothing to init. The serving layer
  must request the whole adaptive ladder down to the bottom
  (`SABR_MAX_REQUESTED_VIDEO/AUDIO_FORMATS` = 16/5).
- Declaring `initialization_format_ids` (f2) changed nothing: the
  captures never sent it and still received every init. Not sent.

The push itself, once YouTube selects the format: `MEDIA_HEADER` (f8=1
"first in stream", f14 = total push length = init + index) followed by
ONE `MEDIA` part carrying `init ‖ sidx` (f14 bytes). The client needs no
range GETs against googlevideo: the whole segment timeline comes from
that push.

**Timeline building without waiting.** `segment_index.rs` parses the MP4
`sidx` (v0/v1; reference count at box offset 30, 12-byte entries at 32:
ref_type|size, duration ticks, and a third word that is the constant
`0x9000_0000` in every entry of the live fixture — treated as reserved
and ignored, matching the googlevideo library which reads only the first
two words) into one row per
segment: sequence 1..N, start from the media header (or the sidx
earliest_presentation_time), per-row duration ms, exact byte lengths.
The live fixture covers the full media: 38 refs totalling 2,703,872
ticks = 211,240 ms (video 394); the audio sidx covers 22 refs. WebM
delivery is served by `parse_webm_cues` (Cues track positions from the
init push) with the same row shape; no live WebM fixture existed in this
step, the parser is unit-tested on a synthetic Cues cluster.
`SabrStream` seeds these rows at init time, before any media arrives,
so `/x/dash` builds a complete SegmentList up front; measured media
headers then overwrite the seeded rows with exact delivery data.

### Forward-playback gap (3b2) — what the live runs measured

Six live e2e runs (2026-12-02) established, in order:

1. **The PREPARATION shape matters.** Only a request WITHOUT
   `media_start_time_ms` (f11 of ClientAbrState) gets `FORMAT_INITIALIZATION_METADATA`
   + the init/index push. A request carrying that field is ACTIVE
   playback: media comes without init and no FIM ever arrives. (This is
   what the 3b "no init via the session" runs hit.) `build_request`
   therefore sends the field only once an init has been received
   (`DriverVars::init_seen`).
2. **YouTube pushes only a few segments and then goes silent.** A real
   player keeps its `playerTimeMs` advancing as it plays, and YouTube
   streams roughly a buffer ahead of that reported time. Our driver is
   demand-driven and reports a frozen frontier, so after the opening
   push (init + index + 1–2 media segments per selected format) nothing
   more arrives: `get_segment` for the third segment waits and 504s.
3. **Sequence spaces differ.** Pushed media headers carry YouTube's own
   `sequenceNumber` (fixture: 1, 2, …) while the sidx seeds our rows at
   1..N; the numbers only coincide for the first pushed segment. The
   media header's f6 byte offset (`start_byte_range`, contiguous behind
   the init push: 0 init, 1188, 115161, … live) is the reliable
   identity, so `stream.rs` anchors measured segments onto the seeded
   rows by byte offset (`anchor_sequence`) and keeps the seeded row
   values (start/duration/size agree with the headers).
4. **A position estimate must not count seeded rows.** `position_ms`
   used the last timeline row, which after pre-seeding is the end of
   the media; every uncached segment then looked "behind the player"
   and triggered a seek request, which cleared the buffered report and
   confused the server's responses. It now measures the last
   **received** segment only.

Current policy in `segment_lookup`: segments at the cached frontier
wait for the push; every segment past it is demanded with a seek to its
start time (rate-limited by `min_seek_distance`). This matches the
server's observed behaviour but has NOT yet been verified live: the
last verified state is MPD (38 video + 22 audio rows, both inits,
first segments) serving correctly, with the run failing on a video
segment past the opening push (`net_sabr_http_end_to_end`, kept
`#[ignore]` with this reason). yt-sabr-3b2b: one live run of the
demand-seek policy; if YouTube's answer to a seek-to-frontier is not
"stream from there", the fallback is to advance `playerTimeMs`
ourselves (pretend playback at the serving frontier) instead of using
seek requests.

### yt-sabr-3b2b — three live runs, what was sent and answered

Three live e2e runs (2026-12-02, `net_sabr_http_end_to_end`), each the
same flow: one request, then the manifest, then the first video
segment. All three: MPD complete (38 video + 22 audio rows seeded from
the init push's `sidx`), **both inits served**, then the first video
segment 504s after `request_wait` (15 s). Part types/fields only:

- **Run 1 (demand-seek policy as shipped).** Sent: request f1
  (ClientAbrState: f34 visibility, f28 player_time omitted at 0), f5,
  f16/17, f19; **f4 absent** (PREPARATION). YouTube answered: parts 35
  (NextRequestPolicy), 42 (FIM), 20 (`is_initialization`)/21/22 —
  init + `sidx`, **zero non-init media headers**. Demand-seek could
  not even seek: no media ⇒ no position ⇒ the probe waited, and the
  segment 504s. (Earlier 3b2 runs DID receive 1–2 media parts in the
  opening push; these three did not — the opening push is not stable.)
- **Run 2 (fallback: drive = re-post from the serving frontier keeping
  position+buffers, no forward seek).** Sent: same request 1; on the
  cold-start demand a DRIVE re-request — but at frontier 0 the encoder
  omitted f4 (proto default), so request 2 was wire-identical to
  another PREPARATION. Answer: no non-init media parts on either
  request; segment 504s.
- **Run 3 (f4 presence-modelled: post-init requests carry explicit
  f4=0).** Sent: request 1 as in run 1 (f4 absent); request 2 (drive)
  with **f4 present = 0**, f1 present. Answer: parts 35/42/20/21/22 as
  before, **still zero non-init media headers** within 15 s of the
  ACTIVE-shaped request; segment 504s.

Conclusion so far: an explicit ACTIVE request (f4=0, fresh) issued
right after the prep push does NOT by itself start a media stream —
whatever makes YouTube stream is not just presence of f4. Remaining
hypotheses for a follow-up step: (a) the request must echo a *grown*
state — real clients also fill f1 subfields (bandwidth/throughput
arrays f23, viewport f18/19) and echo buffered ranges (f3) after
playing; (b) the opening push carrying media may depend on fields we
leave zeroed in ClientAbrState; (c) session-stickiness: a real client
keeps ONE long request open from the start and never re-posts at
frontier 0. Evidence per run: three separate runs, same shape, minutes
apart, so (c) is unlikely alone. The 3b2b code (drive policy + f4
presence + offline tests) stays: it replaces seeks that never worked
with re-requests a player really makes, and all offline suites pass.

### yt-sabr-3d — request aligned to the verified reference client

Changes (all verified against the PipePipe SABR docs and the googlevideo
5.0.1 protos, numbers cross-checked field by field):

- Identity match: the SABR session now presents the SAME Innertube client
  as the player response that produced the SABR URL. The extractor's
  player-client order is [IOS, Tv], so SABR sends the IOS identity
  (clientName 5, version 20.03.02, iPhone iOS 18.2.1, model iPhone16,2,
  matching user agent). `rustypipe::client::innertube_client_identity`
  (vendor patch #9, additive) exposes the constants; a unit test pins the
  SABR identity against the extractor's first-choice client (drift guard).
- Playback requests (top-level f4 `playerTimeMs` present) declare the
  ACTIVE tracks in top-level f2 (≤1 audio, ≤1 video, no itag twice).
  Preparation (first request only) sends no f2.
- Playback ClientAbrState: f18/f19 viewport from the active video format,
  f21 resolution class (≥360), f23 bandwidth estimate (summed format
  bitrates until measured throughput takes over), f28 playerTimeMs,
  f34 visibility 1, f35 playback rate 1.0, f40 track-mode bitfield only
  when one track type is missing.
- Every follow-up request (rn ≥ 1) is playback-shaped, whether or not the
  inits have arrived — the reference client includes playback state "for a
  follow-up request"; repeated preparations are the one shape measured to
  keep YouTube in the preparation push. The first request stays the
  minimal preparation (only shape measured to earn the init pushes).
- Buffered ranges per track: start 0, duration = end of the last
  CONTIGUOUS run (never past a hole), with segment indices.
- Diagnostics: the driver records every STREAM_PROTECTION_STATUS (part
  58) status value; `SabrStream::protection_status_values()` exposes the
  values (values only — never tokens, cookies or URLs) for tests/callers.

Live evidence (2026-12-02, three SABR runs; the player fetch retried once
returned a plain adaptive-URL response with no SABR URL — variance):

- IOS identity: protection-status values [1] = ok (per googlevideo
  StreamProtectionStatus 1 ok / 2 attestation pending / 3 protected), so
  NOT an attestation refusal. Init (ftyp+moov) pushed; still zero media
  parts; first segment 504s — identical symptom to 3b2b.
- MWEB identity (same formats): the SABR server answered an explicit
  `sabr.no_audio_selected` error — proof the server parses our field-2
  selection, and that cross-identity format reuse is rejected.

Conclusion: the request now matches the verified reference shape in every
field we can observe, protection status says ok, and the server
demonstrably reads our track selection — yet anonymous sessions receive
preparation parts + inits and never media parts. The remaining hypothesis
is session attestation (PO token minted against an attested player),
tracked as the PO-token follow-up. `net_sabr_http_end_to_end` stays
`#[ignore]` with this reason; `net_sabr_stream` now prints the recorded
protection-status values.

## PO tokens + botguard sidecar (yt-sabr-4a, as built)

- Enable path: `[youtube.botguard] bin` (+ optional `snapshot_file`, default
  `<data_dir>/rustypipe/bg_snapshot.bin`). Without `bin` the extractor is built
  with `no_botguard()` explicitly, so rustypipe's auto-detection (PATH/CWD)
  cannot fire; behaviour is byte-identical to yt-sabr-3d.
- `[proxy.sabr] player_client` (`mweb` default | `desktop`) selects the client
  for the SABR player fetch (`Extractor::streams_fresh` → vendored
  `player_from_client`, which fetches with minted content PO tokens). The SABR
  session identity (request `clientInfo` + transport UA) follows this client via
  `extractor::sabr_client_identity(client)`. Identity matrix: MWEB `clientName` 2
  (browser UA), Desktop WEB `clientName` 1 (browser UA), Ios 5 (com.google.ios UA).
- Our own `BotguardClient` (crates/extractor/src/botguard.rs) speaks the sidecar
  CLI (`--snapshot-file <p> -- <ident...>` → tokens + `valid_until=`/
  `from_snapshot=`; `--version` → "rustypipe-botguard-api N"): content-token
  minting per video id, cached until `valid_until − 5 min`
  (`BOTGUARD_TOKEN_REFRESH_MARGIN`), fallback validity 12 h when the binary
  reports none, hard call timeout 10 s (`BOTGUARD_CALL_TIMEOUT`), typed
  `ExtractError::Botguard` (stderr tail ≤ 200 chars; stdout, where tokens live,
  never appears in errors). `streams_fresh` treats a token failure as
  non-fatal: warn once, continue token-less.
- Token flow: `Streams.po_token: Option<PoToken>` (`serde(skip)` both
  directions, Debug `PoToken(<redacted>)`, accessor `expose()`) →
  `SabrStartInput.po_token` → streamerContext field 2 on every SABR request;
  plus `pot=<urlencoded token>` appended to every init-segment range-GET
  fallback URL (`?`/`&`-aware). Never in `/streams` JSON, caches (the cache
  strips it via serde skip; SABR always uses `streams_fresh`), logs or API
  errors (mapped to a generic upstream error).
- Freshness chain fixed on the way: `streams_fresh` now passes through
  `Arc<dyn Extractor>` (shared_arc.rs) and `RateLimitedExtractor`
  (rate_layer.rs) instead of silently falling back to the cached `streams`.
- Offline proof: fixture `crates/extractor/tests/fixtures/fake-botguard`
  (API-1 CLI double with FAIL/HANG modes) drives the version/cache/timeout/
  typed-error/redaction tests; `crates/extractor/tests/net_botguard.rs` are the
  ignored live tests (fail loudly when `RENARD_BOTGUARD_BIN` is unset).
  Live validation (MWEB then desktop, with `prefer` on): yt-sabr-4b.

## Live botguard runs (yt-sabr-4b, 2026-12-06)
Run in a cloud session (the desktop was offline) with the pinned
`rustypipe-botguard` v0.1.2 x86_64-linux release (sha256
`4f2ec561…3129`, see INSTALL.md).
- `net_botguard_version_probe`, `net_botguard_mints_a_content_token`: pass
  (API version 1; a content token is minted in < 1 s and cached).
- `net_botguard_sabr_player_path_mints_a_token` (MWEB player response):
  FAILS before any SABR request — `Upstream(Extraction(Deobfuscation("could
  not extract sig fn name")))`. Every web-family client (`Mobile`, `Desktop`)
  makes rustypipe fetch deobfuscation data from the player JS first, and the
  vendored 0.11.4 regex deobfuscator cannot parse the current player
  (05692067). Upstream rustypipe: last release 0.11.4 (2025-04-23), last
  deobfuscator change 2025-04-23, so no upstream fix exists. Desktop has
  the same dependency, so it was not run separately.
- Found and fixed on the way: with botguard configured rustypipe reorders its
  player clients to `[Desktop, Ios, Tv]`, and a deobfuscation error does not
  fall through to the next client (`ExtractionError::switch_client` is
  false for it), so enabling botguard broke EVERY plain `/streams` call.
  `RustyPipeExtractor::streams` now pins the plain path to
  `PLAIN_PLAYER_CLIENTS = [Ios, Tv]` (rustypipe's botguard-off order);
  live regression test `net_botguard_plain_streams_still_work`.
- `net_sabr_http_end_to_end` can now run with botguard: set
  `RENARD_BOTGUARD_BIN` (and `RENARD_SABR_PLAYER_CLIENT=mweb|desktop`,
  default mweb); without it the test keeps the anonymous IOS path.
- Blocker / next: a maintained player-JS challenge solver (n + sig) for the
  web-family clients. Candidate: yt-dlp's `yt-dlp-ejs` solver bundle
  (Unlicense; bundles meriyah ISC + astring MIT; 0.9.0 released
  2026-12-05; ~150 KB of JS) executed in the rquickjs engine the vendored
  rustypipe already links — no new crate. Not yet tried against the live
  player; needs the owner's go-ahead (new vendored third-party code).

## Web-client SABR with a solver (yt-sabr-4c, 2026-12-06)
- Player JS: vendored yt-dlp-ejs 0.9.0 solver run in QuickJS (rquickjs
  0.15; rustypipe patch 10). Live: n and sig solved for player 05692067;
  ~5 s once per player version, then ~1 ms per call. `net_botguard_*`: all
  four pass (cloud session).
- rustypipe now keeps URL-less formats of a SABR-only response and applies
  the `n` transform to `serverAbrStreamingUrl`. Without the transform the
  SABR POST answered HTTP 403 even from a stable IP; with it, 200.
  Trap: a SABR-only answer therefore has non-empty format lists. Test for
  plain links with `Streams::has_plain_links`, never with `is_empty()`
  (fix-sabr-only).
- Cloud-session caveat: from the cloud container googlevideo answered 403
  regardless (egress IP not stable); live SABR runs were done on the
  MacBook VM (aarch64, stable IP) with a cross-built test binary
  (`cargo zigbuild --target aarch64-unknown-linux-gnu.2.35`).
- MWEB live run (dQw4w9WgXcQ, botguard v0.1.2): rn 0 → parts 47/58/52/53
  (protection status present), 42 FIM for several formats, init pushes
  (EBML, init+Cues) for 243 (VP9 360p), 251 (Opus), later 271; media
  header + media + end for 243 seq 1 (131 920 B = Cues row 1 exactly) and
  251 seq 1. The byte anchor (`start_byte_range` − init push length) maps
  pushes onto the Cues rows correctly.
- WebM Cues parser fixes: CueClusterPosition is `0xf1` (we read `0xf7`,
  CueTrack), and a Segment whose declared size passes the push end (DASH
  init push) is searched as far as the bytes go. Timelines: 243 → 38 rows,
  251 → 22 rows.
- Remaining: rn 1 (player time 5240) brought media for a NEW format 271
  (1440p): YouTube ramps up from its cold-start format toward the state
  we report (active video = ladder head 313, viewport/bandwidth from it),
  so the manifest's 243 seq 2+ never arrives → 504. Next (yt-sabr-4d):
  make the active format / reported resolution follow the format the
  player requests.

## Web-client SABR end to end (yt-sabr-4d, 2026-12-06)
`net_sabr_http_end_to_end` passes live (MacBook VM, botguard v0.1.2,
dQw4w9WgXcQ) for BOTH web clients, three runs each, the last with the
final build: manifest, inits, three video + three audio segments, a range
request and a seek (to segment 33, anchored byte-exact). The session plays
the format YouTube starts with: MWEB 243/251 (VP9 360p + Opus); desktop
picked VP9 up to 313 (2160p) + 251. Five changes, each found live:
- **Format pinning.** A player's `get_init` / `get_segment` pins that
  format as the active track: field 2, viewport f18/f19, resolution class
  f21 and bandwidth f23 (the pinned bitrates, not measured throughput)
  follow it, and the preferred list (16/17) narrows to it on playback
  requests (the preparation request keeps the full ladder so every init
  still comes). Until a player pins, the session adopts YouTube's own
  cold-start choice — the first init it pushes. Reporting the ladder head
  instead made YouTube ramp 243 → 271 and abandon the manifest's format.
- **Field 2 = initialized formats only.** Field 2 tells YouTube which
  formats we already hold an init for (FIM part 42 or an init push), as
  googlevideo's reference client does. Declaring the active formats
  regardless made desktop push media for 313/251 and never an init (502
  on the init route). MWEB hid this: its first response always pushes
  the inits.
- **SABR contexts (parts 57 / 59).** Desktop's first response carries
  only a `SABR_CONTEXT_UPDATE` (57; 92 bytes), a part 67 (2 bytes; UI
  snackbar, ignored) and a 4 s backoff policy; it repeats that forever
  until the context is echoed. Contexts are stored by type (write policy
  2 = keep existing) and sent in `streamerContext.sabr_contexts` (f5)
  while active (`send_by_default`, or started by a
  `SABR_CONTEXT_SENDING_POLICY` 59); stopped ones are listed as unsent
  types (f6), discarded ones dropped. Once echoed, desktop streams.
- **Drive deferral.** A drive no longer cuts a response that is still
  delivering: it waits until the body has been quiet for 500 ms
  (`DRIVE_QUIET`). Cutting mid-segment made YouTube resend that segment
  from its start, so each request yielded about one segment.
- **The waiter spin (the real stall).** `SabrStream::wait_for` re-awaited
  a completed `tokio::sync::Notified`, which stays ready: after its first
  wake-up a waiting request spun until its 15 s deadline without yielding.
  On a current-thread runtime (the tests) that starved the session and
  pump tasks entirely — no chunk, no timer, no drive ever ran — which is
  what the "drive suppressed / second response stays open" symptoms of
  earlier live runs were; in production it burns a worker thread per
  waiting request. A fresh `Notified` is now armed after every wake-up.
  Related: the transport's 30 s idle timer was armed without being
  polled, so it never woke a reader on a truly stalled body; fixed.
- Field 2 / 16 / 17 / contexts never carry credentials; context values
  are opaque and never logged (`SabrContextUpdate`'s Debug prints the
  length only).

## First browser run of the SABR path (2026-12-06)
`tests/browser/sabr_watch.cjs` (Playwright, headless Chromium) against a
server with `[proxy.sabr] prefer = true` and botguard, on the MacBook VM:
`/ui/watch` now plays dQw4w9WgXcQ through `/x/dash` + `/proxy/sabr/` for
both web clients, and keeps playing past a seek to 100 s. Three bugs, none
visible to the Rust-side tests:
- **Manifest.** `SegmentList` carried an `initialization` attribute (valid
  only on `SegmentTemplate`) and no timing; Shaka rejected it and the page
  fell back to the native player (which had nothing to play). Now:
  `<Initialization sourceURL>` + a `<SegmentTimeline>` of the emitted
  durations (runs folded into `r`), in DASH order.
- **Counting steered responses.** Responses abandoned for a seek or a
  drive counted as "redirects without media" → `RedirectLoop` after a
  seek. Only answers that end on their own count now; `RedirectLoop` only
  for actual redirects.
- **The end of the video.** The driver re-posts as each window ends, so it
  pulls the whole video early; past the end YouTube answers empty, and the
  session then failed — every later segment (e.g. after a seek back to an
  evicted one) answered 502. After three empty answers in a row the driver
  now parks until the consumer steers (seek or drive).
- The 502 body of a failed SABR segment names the failure kind (e.g.
  `session:stalled`) — a label only, never upstream text.

## Full ladder, seeding and steering (sabr-ladder-1, 2026-12-19)

Live on the owner's desktop (mweb + desktop with botguard, and IOS with it
off), dQw4w9WgXcQ and others, Shaka with ABR off switching 2160p ↔ 360p.
- **Index seeding** (`api::sabr_index_seed`): after the session opens, each
  format with a URL and an index behind its init (`initRange` 0..,
  `indexRange` after it) gets one range GET `bytes=0-{indexEnd}` (5 s
  budget, all formats concurrently) and `SabrStream::seed_init_and_index`
  stores the init and the whole timeline (sidx or WebM Cues). The manifest
  then lists every requested format at once (about 3 s, was 15–19 s for
  the few formats YouTube pushed). Web-client streams have empty URLs:
  the URL comes from the plain (IOS/TV) answer's stream with the same
  itag AND `lastModified` (`seed_urls`). Empty URLs are never used as init
  fallbacks either.
  A session opened as the viewer (signed in) skips the plain fetch while
  `Extractor::guest_flagged` (the attestor's bot-check pause) and so goes
  unseeded (skip-seed-1, 12-25): that guest fetch would only meet the bot
  check. Unseeded, the manifest has only the formats YouTube pushed (the
  live kept-session test: 62 SABR URLs instead of 716).
- **Readiness**: seeded inits are not an answer. `SabrStream::readiness`
  is `Pending` until the session delivered a segment or a FIM itself,
  `Ended` once it finished. The manifest waits for `Answered` and falls
  back to the plain manifest on `Ended` or timeout: a stream YouTube
  refuses (Big Buck Bunny `aqz-KE-bpKQ`, "protected" after rn 0) now gets
  the plain manifest in about 2.5 s instead of a SABR manifest whose
  segments all 502.
- **Manifest**: one AdaptationSet per mime type (`video/mp4`,
  `video/webm`, …): MP4 AV1 inside a `video/webm` set stalled Shaka.
  Bandwidth = the player response's nominal bitrate (a pushed header
  measured 36 kb/s for 243).
- **Controls apply once**: the session's control watch keeps its last
  value, and the driver re-applied a `Seek` at every loop top, so each
  request after one seek restarted at the old target with an empty buffer
  report (audio/video seek ping-pong). Seeks and drive targets now apply
  only when new; a wake from parking or from a policy backoff counts as
  new (those waits already marked the value seen; the backoff wait used to
  drop it, which lost seeks on IOS, whose late answers carry a backoff).
- **Drive targets**: a drive re-posts from `min(demanded segment start,
  session frontier)`; the target is applied when the request is built
  (media still arriving on the abandoned response cannot raise it). The
  frontier is the max over ALL formats, so after a quality switch it could
  sit at the video's end and a drive from there never brought the new
  format's segment. A format with no media of its own whose estimate lies
  behind the frontier (or beyond the drive window) seeks instead.
- **Steerable header wait**: at the end of a video YouTube may hold a
  request without sending headers (IOS client, which pushes the whole
  video in seconds). The POST await now also watches the controls: a seek
  abandons it at once, a drive after `DRIVE_QUIET`. Before, a quality
  switch there waited until Shaka's 30 s timeout (error 1003), and the web
  player dropped Shaka.
- **Network retries**: a `request`, `body` or `read-timeout` transport
  error re-posts (up to `MAX_TRANSPORT_RETRIES` = 3 in a row without
  media, waits 0.5/1/1.5 s, steerable); an HTTP status stays fatal. One
  such error used to end the session (every later segment 502,
  `session:transport`, seen live once on a cold start).
- **Detached open**: the manifest handler runs the SABR open in its own
  task. The web player drops a manifest request after 10 s and asks again;
  on a fresh data dir the first open (first botguard / player fetch) takes
  ~15 s, and each dropped request cancelled its open, so a fresh install
  never played its first SABR video (also on the previous commit). The
  retry now waits on the table gate and gets the finished stream (~16 s).
- **Identity**: `SabrServe` takes the player client from the extractor
  (`Extractor::sabr_player_client`): IOS while botguard is off or
  unusable, whatever `[proxy.sabr] player_client` says.


## Wait tickets (sabr-web-2, measured 2026-12-24)
- 12-27 (two networks, guest, dQw4w9WgXcQ): a desktop WEB session is
  announced a 4.0–4.8 s wait ~130 ms after it opens, every time; MWEB
  none (first segments after 0.6–0.9 s). The browser's first SABR request
  after a `get_watch` (capture 2026-12-27) got 1–13 MB of media within
  0.2 s, no wait. Media segments are numbered from 1: asking for
  segment 0 waits forever (a test and the manifest's drive did).
- The wait is an ad break (fork session, both Chrome captures, 26
  starts; checked here on chrome-1227): a wait came exactly when the
  player answer had `adSlots`. Chrome then opens a second SABR stream
  (another cpn) at the same instant, which gets media at once: the ad.
  `adPlacements` without `adSlots` gives no wait. Live, guest: desktop
  3 of 4 videos had `adSlots` and a 4–16 s wait; MWEB 0 of 4. Not
  distrust, not the transport: Renard waits where Chrome shows the ad.
  Never report an ad as shown when it was not.
- A manifest slower than 2 s logs `sabr: <id> slow start: open N ms,
  announced wait N ms, described after N ms more`.
- A first response may carry only NEXT_REQUEST_POLICY with `backoffMs`
  (4–24 s seen), SABR_CONTEXT_UPDATE (57) of type 5 (a ms timestamp, the
  same duration and an opaque blob) and part 67: no media, no protection
  status. The next request echoes the context (streamerContext f5) and
  media follows with status 1. Real browsers get them too.
- `ServerWait` (session.rs) holds the announced wait's end;
  `SabrStream::server_wait_until` exposes it; `wait_for` and the DASH
  manifest wait stretch their deadlines past it (`MAX_BACKOFF_MS` 30 s
  still ends the session). The web player's manifest request allows 45 s.
- Real-browser request fields: sabr-web-3 below; what is left is
  PLAN.md "Now" sabr-web-5.

## Browser layout (sabr-web-3, capture 2026-12-24)
- Client state, desktop Chromium: 18/19 player size, 21 = 0, 23
  bandwidth, 28 player time, 29 ms since seek, 34 = 5 inline player /
  0 large, 36 ms since start, 38 capabilities, 39 ms since the last user
  action, 40 = 3, 46 = 1, 57 latency (ms, from the second request), 58 =
  0, 59 = 2160 on a video's first request else 8192, 68 = 0, 71 = 1, 72
  display {1:0 2:q 3:480|0 4:720|0 5:q 6:0} (q = the short side of the
  best format), 76 = 0, 79 {1:{1:1 2:0} 1:{1:2 2:0} 1:{1:2 2:1}}, 80 = 1
  on the first request, 4 on a later one with no initialized format, 85
  = 1. No 35 (playback rate), no 69.
- 38: per video codec (AV1 8, VP9 4, H.264 2, in that order) {1 codec,
  2:1, 3 height, 4 width, 11 fps, 12 bitrate, 15:0} of its tallest
  format; per audio codec (AAC 1, Opus 3) {1 codec, 2:2, 6:0}; then
  4:{1:249 1:350} and 5:3 (constant).
- Encoding: the browser writes message lengths as padded varints: 3
  bytes for fields 1, 2, 3, 3.1, 6, 16, 17, 19, 19.1, 19.5, state 38,
  38.4 and 79; 2 bytes for a format id's xtags; strings, bytes (5, 19.2,
  19.3) and the small blocks (38.1, 38.2, 72, 79.1) minimal.
- Client info: 1 `en_US`, 16 = 1, 17 version, 18 `X11`; no device or OS
  version. URL tail `cpn, cver, rn, alr`; `rn` counts from 1 per page.

## Browser behaviour (sabr-web-5, captures 2026-12-24)
- No field 4 ever. The first request (no 2, no 3, player time 0) already
  gets inits and media for the formats YouTube picks; later requests
  carry the active formats (2), buffered ranges (3) and player time; a
  full buffer is answered with backoff 2000 and no media.
- Seek: player time (28) set to the target, the old buffered ranges kept;
  YouTube streams from the new time (a time inside the buffer gets
  nothing). 17 appears only on seek requests (the formats at the picked
  resolution, e.g. 399+248 for 1080p).
- Manual quality: state 13 ms since the pick, 14 = 2, 16 = the
  resolution, 21 = the same (0 on auto); YouTube then picks the format at
  that resolution, codec its own choice; the pick lasts across videos.
- 16 only for videos with several audio tracks (with streamer context 4
  = {5:{1:{2:"en"}}}); field 6 on 4 of 88 requests ({1 format, 3 2|4,
  4 {1,2,3:1000}, 5 98304, 6 n}, meaning unknown); state 76 per video.
- Renard (WEB): no field 4, seeks by player time with ranges dropped, the
  pinned video's resolution as a manual pick, 57 = the previous
  request's header wait. It keeps 16/17 = the pinned format: live
  without 17, YouTube kept AV1 398 when H.264 136 was asked, and the
  session stalled; with 17 = [136] it switched.

## Browser identity (sabr-web-6, capture 2026-12-24)
- Player request (`/youtubei/v1/player`): headers accept `*/*`,
  accept-language, authorization, content-encoding gzip, content-type,
  cookie, device-memory, origin, priority `u=1, i`, referer
  `https://www.youtube.com/`, sec-ch-dpr, the eleven `sec-ch-ua*`,
  sec-ch-viewport-width, sec-fetch-* (empty/same-origin/same-origin),
  user-agent, x-goog-authuser, x-goog-visitor-id, x-origin,
  x-youtube-bootstrap-logged-in, x-youtube-client-name/version. The same
  on all 13 player requests. Renard sends all but content-encoding.
- `Authorization`: `SAPISIDHASH t_h_u SAPISID1PHASH t_h_u SAPISID3PHASH
  t_h_u`, h = sha1(`{user id} {t} {cookie} https://www.youtube.com`), the
  user id the first part of the datasync ID, cookies SAPISID,
  `__Secure-1PAPISID`, `__Secure-3PAPISID` (verified on the capture).
- SABR POST: no content type, accept `*/*`, cache-control/pragma
  no-cache, origin/referer youtube.com, sec-fetch-* empty/cors/cross-site,
  sec-fetch-storage-access active, the eleven client hints; no priority.

## Audio track tags (fix-dub-track, probed 2026-12-26)

- Every client sends a format's `xtags` as base64url protobuf: repeated
  entries `{1: key, 2: value}`. For example
  `ChEKBWFjb250EghvcmlnaW5hbAoNCgRsYW5nEgVlbi1VUw` is `acont=original`,
  `lang=en-US`, and `...dubbed-auto...lang=ta` is YouTube's Tamil auto-dub.
- rustypipe reads `acont`/`lang` only in the plain `k=v:k=v` form. For the
  WEB/MWEB answers (guest fresh and signed in, the ones SABR plays) it
  left every audio track untyped, and `original_audio` then counted every
  dub as original. `extractor::convert` now fills the type and language
  from the protobuf when rustypipe gave none (tracks only).
- b1_yS1SeTvs (20 dubs): the plain answer has 5 originals, the web answers
  12. They are the same `en-US.4` track in three variants per itag: plain,
  `drc=1` (stable volume) and `vb=1` (voice boost). All count as original;
  which variant a session plays is not chosen yet.

## Playback reports (yt-watch-reports, Firefox capture 2026-12-27)

From the owner's signed-in Firefox (sanitized report; ~4.5 min, a seek, a
manual quality pick, a pause):
- Sent and answered 204: `/api/stats/playback` once (~3.7 s after play),
  `/api/stats/watchtime`, `/api/stats/atr` (body `atr` = the attestation
  response, 2.5 KB, not sent by Renard). Blocked by the owner's blocker
  (status 0), and the account plays fine without them: `/api/stats/qoe`,
  `/youtubei/v1/log_event`, `/ptracking`.
- The URLs are the player response's `playbackTracking.videostatsPlaybackUrl`
  / `videostatsWatchtimeUrl` `baseUrl` (keys confirmed in yt-dlp's
  `_mark_watched`). The base URL carries the signed ids (`ei`, `plid`,
  `of`, `vm`, `cl`), `docid` and `len`; the player adds `ns=yt
  el=detailpage cpn ver=2 cmt fs rt lact state volume muted rtn rti st et`
  (`final=1` when leaving) and the browser identity (`c cver cplayer=UNIPLAYER
  cbr cbrver cos cplatform hl cr`).
- `rt` is seconds since play started. Scheduled reports at rt 10, 20, 30,
  ~54, then every 40 s (`rtn` names the next). A pause and a resume each
  report at once (the resume with an empty range at the position). After
  a seek, `st`/`et` are comma lists of the ranges played since the last
  report.
- The page POSTs with form body `session_token=` (the page's XSRF token)
  and page headers (`x-youtube-identity-token`, `x-youtube-page-label`,
  `x-youtube-ad-signals`, ...); cookie, no `Authorization`. Renard has no
  page, so it sends plain GETs like yt-dlp (whose comments say they mark
  the history) with the browser profile's headers and the cookie.
- The cpn is shared with the SABR session that plays the video, as the
  page's is (`WatchReportUrls.cpn` → `SabrStartInput.cpn`).
- Unconfirmed: whether YouTube counts GET reports without `session_token`
  as watching. Check after a deploy: the account's YouTube history lists
  videos watched through Renard.

## The page's own fetch (yt-get-watch, capture 2026-12-27)

- The signed-in Chrome of the session's account (server address, plays
  fine while Renard's `player` calls were refused): no
  `/youtubei/v1/player` call at all. The first video's player answer is
  in the watch HTML (`GET /watch`); every click is one
  `POST /youtubei/v1/get_watch?prettyPrint=false`, then `/next`.
- `get_watch` body (gzip, `content-encoding: gzip`): `context` (the
  client block of "Browser identity" plus `clickTracking`,
  `adSignalsInfo`, `request.consistencyTokenJars`), `playerRequest`
  {videoId, params (16 chars, from the link), playbackContext
  {contentPlaybackContext {currentUrl, vis 0, splay, autoCaptionsDefaultOn,
  autonavState, html5Preference, signatureTimestamp, referer,
  lactMilliseconds "-1", watchAmbientModeContext {hasShownAmbientMode,
  watchAmbientModeEnabled}}, devicePlaybackCapabilities}, racyCheckOk
  false, contentCheckOk false, serviceIntegrityDimensions {poToken}},
  `watchNextRequest` {videoId, racyCheckOk, contentCheckOk, autonavState,
  playbackContext {vis, lactMilliseconds}, captionsRequested false}.
- Answer: a JSON array of parts `{responseContext, playerResponse |
  watchNextResponse, responseType, subStreamResponseCompleted}`.
- The 12-24 capture's 13 `player` calls were home-page hover previews
  (long `params`, seconds before the `get_watch` of the same video).

## Driving Chromium: attestor and session keeper (decisions-f)

- Transport: `--remote-debugging-pipe`. Chromium reads commands from its
  descriptor 3 and writes answers and events to descriptor 4, each
  message one JSON text ended by a NUL byte; no "DevTools listening"
  line is printed and no port is opened. `crates/extractor/src/browser.rs`
  puts the pipe ends on 3 and 4 in a `pre_exec` (std cannot place a
  descriptor on a given number; both ends are first copied to 5 or above
  so placing one never closes the other). A missing binary still fails
  `spawn` (`AttestError::Spawn`); a browser that never answers the first
  `Browser.getVersion` is `NoDevtools`. Not yet run against a real
  Chromium in this change (the net tests check it).
- Every DevTools command gets 30 s (`cdp::CALL_TIMEOUT`); a timeout marks
  the connection broken (a message may have been cut). The keeper then
  kills its browser (no `Browser.close` grace) and the next call starts a
  fresh one seeded from every session's last cookies.
- Xvfb gets `-auth <profile>/Xauthority`, a file (0600, in the 0700
  profile) the server writes itself: one entry, family `0xffff` (wild),
  empty address and display number (the number is chosen by
  `-displayfd` later), `MIT-MAGIC-COOKIE-1`, 16 bytes from
  `/dev/urandom`; each field a big-endian u16 length and its bytes.
  Chromium gets `XAUTHORITY`. Checked 12-30 with Xvfb 21 and xdpyinfo:
  `xauth -f` reads the file, a client with it connects, one without is
  refused ("Authorization required"). No `xauth` binary is needed.
- Attestor gate: `Extractor::note_guest_sabr` (the DASH route for a
  guest who would get SABR, and the guest fetches of SABR opens in
  `sabr_serve.rs`) stamps the last guest SABR use and wakes an idle
  refresh. The refresh runs only while that stamp is younger than an
  hour (`attestor::GUEST_IDLE`), so the first guest after an idle spell
  gets plain links while the attestor runs.
