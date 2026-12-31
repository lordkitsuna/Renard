# Test inventory and ignored-test audit (test-audit-1, Nov 2026)

Facts, one per line. Counts are `#[ignore]` attributes across `crates/` (the two
doc-comment mentions of `#[ignore]` in twitch_live_tests.rs / twitch_live_loop.rs
headers are not attributes and are not counted).

## Totals and groups
- Total ignored tests: **393** (384 at the test-audit-1 inventory + 9 `twitch_follows`
  db-reason ignores added in test-audit-2).
- `#[ignore = "requires test database"]`: **343** (the "db suite"; 334 at audit-1).
- `#[ignore = "requires network access to YouTube"]`: **+2** in youtube-chat-1
  (`net_youtube_chat_live_join`, `net_youtube_chat_replay`, both
  `crates/sources/src/youtube_chat/client.rs`); both skip themselves with a
  printed message when no live video / chat replay is available at run time.
- Network-reason ignores: **48**, plus 2 formerly reasonless `#[ignore]` with `net_`
  names (fixed in test-audit-1) = **50** tests selected by the `net_` filter.
- Reason breakdown of the 48: 38 "requires network access to YouTube", 1 "live: runs
  the real binary against YouTube" (`net_binary_...`, server/tests/binary_smoke.rs),
  3 relay lookups (1 each SponsorBlock / DeArrow / Return YouTube Dislike,
  relay/tests/live_relay.rs), 2 "requires network access to the relay servers"
  (server/tests/live_relay.rs), 6 Twitch (2 sources/tests/net_twitch.rs,
  2 with per-test GQL reasons, 2 unit tests in sources/src/twitch/tests.rs + twitch/vod.rs).
- Every network test function name starts with `net_`, so `--ignored net_` selects
  exactly the 50 network tests and the db command's `--skip net_` excludes them.
- `net_browser_ui_smoke` is deliberately NOT `#[ignore]`d: it runs in the regular
  suite (docs/DECISIONS.md).
- There are no `known_broken` tests; the `--skip known_broken` the earlier documented
  commands carried was a no-op and was dropped in test-audit-2.

## Commands per group
- Regular suite: `cargo test -q --workspace -j 8` (includes `net_browser_ui_smoke`
  and `every_ignore_attribute_has_a_reason`).
- db suite: `cargo test -q --workspace --target-dir target/b3 -j 8 --no-fail-fast -- --ignored --skip net_`
- Network suite: `cargo test -q --workspace --target-dir target/b4 -j 8 --no-fail-fast -- --ignored net_`
- The db harness (`crates/db/src/testing.rs`) takes the URL from an env var else the
  gitignored `.agent-db-url` found by walking up; every test asserting DB reachability
  fails at `testing.rs:43` with `PoolTimedOut` while the DB host is down or saturated.

## Guard test
- `crates/server/tests/repo_hygiene.rs::every_ignore_attribute_has_a_reason` fails if
  any non-comment source line contains `#[ignore]` without a reason string; plain std
  file scan of `crates/`, no new dependencies; floor assert catches a broken scan.

## Classification (runs of Nov 26-27, 2026)
- Network suite: 50/50 selected; all pass except one environmental flake below.
- Environmental (upstream, not code): `net_twitch_vod_playback`
  (server/tests/twitch_vod_routes.rs) failed once with `the vod list works:
  Other("service error")` from the public Twitch endpoints; passed on rerun and in
  a full clean run. YouTube "Sign in to confirm you're not a bot" failures: none
  observed in these runs.
- Known flake (AGENTS.md, project notes): `net_comment_with_replies_has_replies_page` — passed in all
  runs of this audit.
- db suite, final run Nov 27 (DB host back up): **334 passed / 0 failed** (98 test-binary
  result lines; `--ignored --skip known_broken --skip net_` selects exactly the 334
  db-reason ignores). No failing or flaky db test was found: during the Nov 26-27 outage
  ALL 334 had failed only with `PoolTimedOut` at `testing.rs:43` (reachability check),
  so those failures were environmental, not test logic.
- Regular suite, final run Nov 27: **950 passed / 0 failed / 384 ignored** (98 binaries);
  includes the 9 `twitch_follows` tests (9/9 pass with the DB up) and the guard test.
  First attempt: 949 / 1 — `net_browser_ui_smoke` failed with `FAILED required checks:
  sponsorblock_loaded` (the `/sponsors/...` fetch aborted in-browser); passed on immediate
  rerun (14 s). Classified flaky/environmental, not touched.
- Network suite full run Nov 26: 50 passed / 0 failed (fresh, no flakes that day).
- test-audit-2 final runs (Nov 27, after the twitch_follows ignores): db suite
  **343 / 0 failed** (98 binaries), regular suite **941 passed / 0 failed / 393 ignored**
  (98 binaries), network suite **50 / 0 failed** (98 binaries, no YouTube bot-check
  failures). `net_browser_ui_smoke` passed 4 consecutive runs (once inside the regular
  suite plus 3 dedicated runs, ~14 s each); the sponsorblock_loaded flake did not recur
  and the check code was not changed (it already waits up to 15 s for the `/sponsors/`
  response; see the finding below).
- Builder-report caveat learned this audit: two builder reports disagreed with
  self-verified foreground reruns of the same commands (inflated per-binary sums);
  for this repo compute totals from the `test result:` lines and spot-check by rerunning
  the suite in the foreground.

## Findings (for test-audit-2)
- RESOLVED in test-audit-2: `crates/server/tests/twitch_follows.rs` (commit 3c3aebf):
  9 tests called `db::TestDb::new()` with NO `#[ignore]`, so they ran in the regular
  suite and failed with `PoolTimedOut` whenever the test DB was unreachable. They now
  carry the standard `#[ignore = "requires test database"]` and run in the db suite
  (343 there, 941 in the regular suite).
- The test DB host was unreachable on the evening of Nov 26 (ConnectionRefused); a
  regular-suite run concurrent with the full db suite also hit `PoolTimedOut` on the
  9 twitch_follows tests — run the db suite and the regular suite sequentially.
- Prompt-era estimate "~45 network" undercounts: actual is 50 selected / 48 reasons.

## twitch-chat-3 (Nov 28) — chat assets
- New file `crates/sources/tests/net_chat_assets.rs`: `net_bttv_chat_assets`,
  `net_ffz_chat_assets`, `net_7tv_chat_assets` (forsen; each tolerant of a
  provider outage, asserts parse shape when the provider answers).
- New file `crates/server/tests/chat_assets_routes.rs`: assets route —
  proxied camelCase shape, 400 bad login, partial provider failure still
  200, cache hit without refetch (fake provider), 404 on the Piped paths.
- In-file units: sources/src/twitch/assets.rs (BTTV global+user, FFZ sets,
  7TV cosmetics fixtures incl. zero-width + host rejection), api/src/chat_assets.rs
  (merge order channel-wins, TTL caches, channel-cap eviction).
- `tests/browser/ui_smoke.cjs` `twitch_chat` extended: canned assets route
  (badge + 3p emote + zero-width overlay), native range beats the asset.
- Proxy: `proxy_config.rs` unit `chat_asset_hosts_are_allowed` (cdn.betterttv.net,
  cdn.frankerfacez.com, cdn.7tv.app).
- Re-measure Nov 28 (the audit totals above predate the twitch-chat steps):
  399 `#[ignore]` attributes (396 before this step), 56 `fn net_` of which 55
  ignored (`net_browser_ui_smoke` still not ignored); `--ignored net_` selects
  the 55. db-reason ignores unchanged at 343.
- twitch-chat-3 final runs (Nov 28): regular suite **984 passed / 0 failed / 398
  ignored** (102 binaries, includes net_browser_ui_smoke), db suite **368 / 0**
  (36 binaries), network suite **55 / 0** (1 failure on first pass,
  `net_twitch_vod_playback` — the documented environmental upstream failure,
  passed on immediate rerun).

## twitch-vod-chat (Nov 28)

- New file `crates/server/tests/chat_vod_routes.rs`: VOD chat replay route
  — camelCase shape with `offsetSeconds`, offset/cursor anchor resolution,
  400s (bad id, out-of-range offset, bad cursor, both params), 404/502
  upstream mapping, cache hit without refetch (fake `VodChatSource`),
  404 on the Piped paths.
- New ignored net test `net_twitch_vod_chat_pages` (sources): page 1 of a
  reference archived VOD, ascending offsets, cursor continuation; tolerant
  of the VOD being gone. Ignored count 398 → **399**.
- In-file units: sources/src/twitch/vod_chat.rs (GQL fixture parsing,
  cursor math incl. empty-page jump, offset clamp, bad ids, stub round
  trip); web twitch_tests.rs VOD replay panel attrs (+ no assets url
  without a login; live page has no replay attrs — the old
  "vod page has no chat panel" test was replaced, it asserted the
  pre-replay shape).
- `tests/browser/ui_smoke.cjs` new check `twitch_vod_chat`: canned VOD
  page + replay JSON (page.route), scripted `<video>` clock; asserts
  buffered in-order playback, page-overlap dedupe, big seek-back clears +
  refetches. Not `#[ignore]`d (runs inside `net_browser_ui_smoke`).
- Final run (Nov 28): regular suite 103 binaries, 1000 passed / 0 failed /
  399 ignored; db suite 343 passed / 0 failed (399 − 56 ignored net);
  net suite 56 run, all pass — the Twitch net tests flake under parallel
  load (`Other("service error")` = public-client throttle), each passed
  its single solo rerun.

## twitch-send-1 (Nov 2026) — new ignored tests
- `crates/server/tests/twitch_send_routes.rs`: 17 db tests
  (`#[ignore = "requires test database"]`) + 1 non-ignored (no-database 404).
- `crates/sources/tests/net_twitch_oauth.rs`: 1 network test
  (`net_twitch_device_flow_start`, reason names the endpoint; starts a real
  device flow, never polls, prints no code or token).
- Unit tests added (not ignored): api `x_chat_twitch_tests.rs` (~14),
  `twitch_chat_send_tests.rs` (5), `send_limit_tests.rs` (4),
  `extensions.rs` (1), db `token_crypto_tests.rs` (7) +
  `twitch_accounts_tests.rs` (8, `#[ignore = "requires test database"]`),
  sources `twitch/oauth_tests.rs` (~15, local wiremock-style stub server).
- Counts above are per-file; the global totals at the top of this file
  predate twitch-send-1 and were not recomputed.

## Counts and runs (readiness-2, Nov 30 2026)
- Current selection counts: **427** ignored tests total, of which **59** are
  `net_` network tests and **368** are db-reason tests (db = 427 − 59; the
  db command's `--skip net_` selects exactly those 368).
- Regular suite, readiness-2 run: **1086 passed / 0 failed / 427 ignored**
  (106 binaries), including the guard test and `net_browser_ui_smoke`.
- db suite, readiness-2 run: **368 passed / 0 failed** (106 binaries).
- Network suite, readiness-2 run: **57 passed / 2 failed / 0 ignored**
  (59 selected, 106 binaries). The two failures were `net_twitch_vod`
  (sources/src/twitch/vod.rs) and `net_twitch_vod_playback`
  (server/tests/twitch_vod_routes.rs), both `the vod list works:
  Other("service error")` — the documented Twitch flake above; the first
  full readiness-2 run of the same code was 55/55 with 0 failures.

## Counts (yt-sabr-1, Nov 30 2026)
- New crate `sabr`: 33 unit tests (`ump_tests.rs` 11, `proto_tests.rs` 9,
  `messages_tests.rs` 13), **no ignores, no network** — selection counts
  unchanged (427 ignored / 59 net / 368 db).
- Regular suite, yt-sabr-1 run: **1119 passed / 0 failed / 427 ignored**
  (108 binaries: +1 sabr lib test binary, +1 empty sabr doc-test binary).
- db suite unchanged **368 / 0 failed** (108 binaries); network suite
  unchanged **59 selected**.

## Counts (yt-patch-2, Nov 30 2026)
- New tests: model `sabr_inputs_never_serialize` (streams_json), extractor
  `maps_sabr_fields` + `sabr_fields_do_not_change_piped_json` (convert
  tests), server `streams_response_never_leaks_sabr_inputs` (routes_streams),
  extractor net `net_sabr_inputs_exposed_by_extractor` (live_sabr_fields.rs).
  Vendored rustypipe gained `sabr_tests` (2 lib tests) — not counted here:
  `vendor/` is outside the workspace; run with
  `cargo test --manifest-path vendor/rustypipe/Cargo.toml --lib` (its own
  Cargo.lock pins an openssl-sys too old for this box; bump
  openssl/openssl-sys in that lock locally, do not commit).
- Ignored total: **428** (+1 net). Network selection `--ignored net_`: **60**;
  db = 428 − 60 = **368** (unchanged).
- Regular suite, yt-patch-2 run: **1123 passed / 0 failed / 428 ignored**
  (109 binaries: +1 live_sabr_fields integration binary).
- db suite, yt-patch-2 run: **368 passed / 0 failed** (109 binaries).
- Network suite, yt-patch-2 run: **60 selected — 59 passed / 1 failed**
  first pass (`net_twitch_vod_page`, server/tests/web_twitch_vod_routes.rs —
  the documented Twitch `service error` flake; passed on immediate rerun and
  on a targeted third run). `net_sabr_inputs_exposed_by_extractor` passed:
  the anonymous **Ios** client supplies both SABR inputs for dQw4w9WgXcQ.


## Counts (yt-sabr-2, Dec 1 2026)
- New tests: sabr `transport_tests.rs` (5) + `session_tests.rs` (18), unit,
  **no ignores, no network** (scripted transport, tokio virtual time). New
  integration binary `crates/sabr/tests/net_sabr_session.rs`: 1 ignored
  `net_sabr_session_anonymous`. Sabr lib binary: 58 tests total.
- Ignored total: **429** (+1 net). Network selection `--ignored net_`: **61**;
  db = 429 − 61 = **368** (unchanged).
- Regular suite, yt-sabr-2 run: **1148 passed / 0 failed / 429 ignored**
  (110 binaries).
- db suite: **368 passed / 0 failed** (110 binaries).
- Network suite: **61 passed / 0 failed** — first fully green net run in
  weeks (the Twitch `service error` flake stayed quiet).
  `net_sabr_session_anonymous` passed: anonymous SABR delivers segments
  without a PO token (docs/research/yt-auth-sabr.md §6).

## Counts (yt-sabr-3a, Dec 1 2026)
- New tests: sabr `stream_tests.rs` (24), unit, **no ignores, no network**
  (scripted transport reused from `session_tests`, virtual time). New
  integration binary `crates/sabr/tests/net_sabr_stream.rs`: 1 ignored
  `net_sabr_stream_random_access`. Sabr lib binary: 82 tests total.
- Ignored total: **430** (+1 net). Network selection `--ignored net_`: **62**;
  db = 430 − 62 = **368** (unchanged).
- Regular suite, yt-sabr-3a run: **1172 passed / 0 failed / 430 ignored**
  (111 binaries).
- db suite: **368 passed / 0 failed** (111 binaries).
- Network suite: **61 passed / 1 failed / 62 selected** — the only failure
  was the known Twitch `net_twitch_vod` `service error` (external; still
  failing on a solo rerun, unrelated to this step).
  `net_sabr_stream_random_access` passed: anonymous SABR random access on
  dQw4w9WgXcQ — init + first segments, then a 2:30 seek served by a
  re-estimated seek request through the table (31 s).
- New tests, yt-sabr-3b: api unit `sabr_serve_tests` (4: sid reuse, owner
  isolation, sweep frees table+fallbacks, init-fallback patching),
  `sabr_proxy_tests` (6: signing round-trip, expire required, wrong
  owner/itag/seq 404s, Range 206/416), `sabr_manifest_tests` (7: golden
  MPD, signed SegmentURLs, cap, classification, duration-from-start-delta
  when media headers omit durations), extractor cached
  `streams_fresh` bypass (1), server route tests `sabr_routes` (9:
  manifest 200/404s, segment auth surface, 503+Retry-After, masking).
  New net test `net_sabr_http_end_to_end` (1) — **known failing until
  yt-sabr-3b2** (live session never yields a timed, init-reachable
  format; see docs/inventory/sabr-wire.md "Live observations"), so it
  stays ignored-with-reason and the net suite does not count it.
- Ignored total: **431** (+1 net). Network selection `--ignored net_`:
  **63**; db = 431 − 63 = **368** (unchanged).
- Regular suite, yt-sabr-3b run: **1199 passed / 0 failed / 431 ignored**
  (110 binaries).
- db suite, yt-sabr-3b run: see the run log (368 expected).
- Network suite, yt-sabr-3b run: `net_sabr_http_end_to_end` is listed as
  known-failing-by-design and stays ignored; the rest of the net suite
  must pass (Twitch `net_twitch_vod*` "service error" remains a known
  external flake).

## Counts (yt-sabr-3b2, Dec 2 2026)
- New tests: sabr lib — `messages_tests` +6 (MediaHeader f13/f14/f15, FIM
  f6/f7/f9/f10), `segment_index_tests.rs` (module; 7: ticks_to_ms, sidx
  v0/v1 + limits, live-fixture sidx for both tracks, synthetic WebM
  Cues, fixture init-push parse), `stream_tests` +1
  (`init_push_seeds_the_full_timeline_before_any_media`) and 1 policy
  test rewritten (`forward_wait_does_not_seek_within_the_drive_limit`
  → `forward_seek_past_the_cache_frontier_demands_the_estimate`: live
  measurement killed the "wait, the push will crawl there" policy).
  sabr integration binary `crates/sabr/tests/net_sabr_capture.rs`:
  1 ignored `net_sabr_capture_fixtures` (the one live capture run) +
  1 regular `fixture_files_have_no_secrets` (hygiene scan of the two
  fixtures under `crates/sabr/testfiles/`).
- Server net `net_sabr_http_end_to_end`: stays **ignored with an
  explicit reason** (serves MPD + both inits + opening segments;
  504s on a video segment past the opening push — see
  docs/inventory/sabr-wire.md "Forward-playback gap (3b2)";
  yt-sabr-3b2b owns the live proof of the demand-seek policy).
- Ignored total: **432** (+1 capture run). db = **368** (unchanged).
- Regular suite, yt-sabr-3b2 run: **1208 passed / 0 failed / 432
  ignored** (114 binaries; totals summed from the per-binary
  `test result:` lines).
- db suite, yt-sabr-3b2 run: **368 passed / 0 failed** (114 binaries).

## Counts (yt-sabr-3b2b, Dec 2 2026)
- No ignored-test changes: the same 432 stay ignored (368 db + 59 net +
  5 `#[ignore = "requires test database"]`-style per the twitch-send-1
  breakdown is unchanged; `net_sabr_http_end_to_end` remains ignored,
  its reason string rewritten to the 3b2b finding).
- sabr lib `stream_tests`: 1 policy test rewritten
  (`forward_seek_past_the_cache_frontier_demands_the_estimate` →
  `forward_demand_within_the_drive_window_redrives_at_the_frontier`:
  the fallback replaced forward seeks with frontier re-drives) and 2
  added (`cold_start_demand_drives_a_second_request`,
  `drive_is_suppressed_while_it_shows_no_effect`). sabr lib binary now
  **91 passed / 0 failed** (from 89).

## Counts (yt-sabr-3d, Dec 2 2026)
- New unit tests: sabr `session_tests` +6 (prep shape has no field 2/f4,
  playback declares field-2 active tracks + f4, muxed-itag dedup, full
  playback ABR state f18/f19/f21/f23/f28/f34/f35 with f40 omitted,
  buffered-range hole caps the duration, protection-status recording),
  sabr `messages_tests` +1 (sticky-resolution golden via the request),
  sabr `segment_index_tests` +2 (width-8 vint parses; hostile vint/box
  bytes rejected by all three parsers without panic — found a real
  u8 shift overflow), extractor +1 (SABR identity matches the extractor's
  first-choice player client — drift guard).
- sabr lib binary now **101 passed / 0 failed**.
- Regular suite, yt-sabr-3d run: **1221 passed / 0 failed / 432 ignored**
  (114 binaries). db suite: **368 passed / 0 failed** (114 binaries).
- Network suite: **63 passed / 1 failed / 114 binaries** — the only
  failure is the ignored `net_sabr_http_end_to_end` (re-run as evidence;
  still ignored, reason rewritten to the 3d finding).
- `net_sabr_http_end_to_end` behaviour changed: a plain adaptive-URL
  player response (no SABR URL, YouTube variance — observed once this
  session) is now refetched up to `MAX_PLAIN_RESPONSE_ATTEMPTS` (3) and
  the run FAILS with "player response had no SABR url" — never a silent
  pass. `net_sabr_stream` summaries now carry the recorded part-58
  protection-status values.

## Counts (yt-sabr-4a, Dec 3 2026)
- New tests: model `po_token_is_never_serialized_or_printed` (JSON both
  directions + Debug); extractor lib +3 (SABR identity per player client,
  `from_config` parsing, explicit-config-only construction incl.
  missing-binary -> `ExtractError::Botguard`); extractor integration
  binary `botguard.rs` +7 (fake-botguard fixture: `--version` app+API,
  mint + cache-until-valid_until + snapshot-path passed, per-video
  tokens, missing binary / failing binary / hang -> hard timeout, all
  typed, none leaking stdout); extractor ignored binary `net_botguard.rs`
  +3 (`net_botguard_*`, fail loudly without `RENARD_BOTGUARD_BIN` —
  yt-sabr-4b); sabr lib `session_tests` +1 (token under f2 in EVERY
  request body, never in the URL; absent token -> no marker); api
  `sabr_serve_tests` +3 (token flows into `SabrStartInput` + identity
  follows client, `pot=` appended percent-encoded on fallback URLs,
  `?`/`&` separator).
- Regular suite, yt-sabr-4a run: **1239 passed / 0 failed / 435 ignored**
  (116 binaries). db suite: **368 passed / 0 failed** (116 binaries).
- Network suite (non-botguard, `--ignored net_ --skip net_botguard`):
  **63 passed / 1 failed / 116 binaries** — the only failure is the
  ignored `net_sabr_http_end_to_end` (run as evidence; still the 3d
  blocker: inits served, first video segment 504, zero media push;
  becomes the yt-sabr-4b validation test with botguard on).
- `net_botguard_*` were NOT run (no botguard binary in the image; by
  design they panic with "botguard not configured" rather than pass
  vacuously).

## Counts (yt-sabr-3c, 12-03)
- New: `crates/server/tests/browser_playback.rs` — ignored network test
  `net_playback_default_path` (spawns a temp no-DB server, runs
  `tests/browser/playback_check.cjs` through `/work/.browser-tools/run.sh`,
  30-min budget, asserts on the JSON-line summary). The script's four areas
  are also runnable standalone against a live server.
- Script areas, live green run (video ids `dQw4w9WgXcQ` 213 s adaptive +
  `jNQXAC9IVRw` 19 s short):
  - `only=streams`: **22 checks / 0 failed** (Piped `/streams` shape,
    proxied URLs, no upstream-host leak; live fetches browser=142
    browser/proxy=61 proxyErrors=0 on the playback runs).
  - `only=mpd`: **14 checks / 0 failed** (manifest well-formedness +
    every Representation's init/index/2 media segments fetched through the
    proxy and container-validated byte-level; live fetches node=84).
  - `only=mse`: **1 check / 0 failed** (byte-level MSE: init + first
    segments appended to MediaSource, `av01` rep 394 + `mp4a` rep 139,
    buffered 19.97 s; live fetches node=9).
  - `only=playback`: **13 checks / 0 failed** (Shaka `/ui/watch` real
    playback: currentTime ≥ 20 s, seek resumes, muted-retry + Unmute
    button via emulated autoplay block, 0 console errors; live fetches
    browser=142 browser/proxy=61 proxyErrors=0).
- Live fetches total across the recorded green runs: node ≈ 93,
  browser ≈ 284 (browser/proxy ≈ 122 of them through our proxy),
  proxy errors 0.
- ~~Known conditional failure (by design): `dash_segments_<id>` fails when
  YouTube serves WebM adaptive formats~~ — resolved in yt-dash-webm-1:
  WebM index ranges ARE Matroska Cues (the 3c sighting did not reproduce);
  the check now validates WebM reps as WebM instead of failing them.
  See docs/READINESS.md item 8.

## yt-dash-webm-1 (12-03)
- `tests/browser/playback_check.cjs`: `dash_segments_<id>` no longer fails
  WebM reps by design. It parses the Cues element at `@indexRange` (accepting
  the standard IDs and the remapped ones YouTube writes: Segment
  `18 53 80 67`, CueTrack `0xf7`, CueClusterPosition `0xf1`), resolves the
  first clusters (positions relative to the Segment data start, found in the
  init bytes), fetches them and shape-checks them. Failure messages now carry
  the first bytes of the fetched index/segment (`hexHead`) for forensics.
  `SEGMENT_ID`/`CLUSTER_ID` became ID sets. No Rust test changes.

## yt-sabr-4b (12-06, cloud session)
- New live test `crates/extractor/tests/net_botguard.rs::net_botguard_plain_streams_still_work`
  (ignored; needs `RENARD_BOTGUARD_BIN`): plain `/streams` extraction must
  keep working with botguard configured. Failed before the fix
  (`Deobfuscation("could not extract sig fn name")`), passes after.
- `crates/server/tests/net_sabr_http.rs`: `live_extractor()` builds the
  extractor with botguard when `RENARD_BOTGUARD_BIN` is set
  (`RENARD_SABR_PLAYER_CLIENT` = mweb|desktop, default mweb); otherwise
  unchanged (anonymous IOS).
- Live botguard results: `net_botguard_version_probe` pass,
  `net_botguard_mints_a_content_token` pass,
  `net_botguard_sabr_player_path_mints_a_token` FAIL (deobfuscation, see
  sabr-wire.md "Live botguard runs"), `net_botguard_plain_streams_still_work`
  pass.
- Cloud-session runs: the browser runner is set with
  `RENARD_BROWSER_RUNNER` (node + global playwright), the test database
  is a local throwaway Postgres; counts match the desktop baseline.

## yt-sabr-4c (12-06)
- `crates/sabr/src/segment_index_tests.rs`: the synthetic Cues fixture now
  uses the standard IDs (CueTrack 0xF7 before CueClusterPosition 0xF1, so a
  parser reading the wrong one fails); new
  `webm_cues_found_in_a_truncated_segment` (EBML header + Segment with a
  declared size past the push end, and with unknown size).
- `crates/server/tests/net_sabr_http.rs`: inits and segments are validated
  per container — fMP4 (`ftyp`+`moov` / `moof`+`mdat`) or WebM (EBML header
  + Segment / segment starting with a Cluster); the ignore reason names the
  format-ramp gap. Live runs on the MacBook VM (cross-built binary).
- vendored rustypipe deobfuscator tests replaced (old regex extractors
  removed); vendor tests are not part of the workspace run.
- Gotcha (seen 12-06): a FAILED live capture (`net_sabr_capture_fixtures`,
  e.g. googlevideo 403 from an unstable egress IP) still writes tiny
  scratch fixtures to `.agent-tmp/sabr-capture/`, and the regular-suite
  hygiene test `fixture_files_have_no_secrets` then fails on them ("has no
  header/metadata parts"). Delete that scratch folder after such a run.

## yt-sabr-4d (12-06)
- `crates/sabr/src/session_tests.rs`: format pinning
  (`a_pinned_format_becomes_the_active_and_only_preferred_track`,
  `the_first_pushed_init_is_adopted_until_a_player_pins`,
  `a_player_pin_overrides_the_adopted_format`,
  `without_any_init_or_pin_the_ladder_head_and_full_preferences_stay`),
  field 2 (`field_2_omits_active_formats_without_an_init`; the older
  field-2 tests now push both inits), SABR contexts
  (`a_sabr_context_update_is_echoed_on_the_next_request`,
  `keep_existing_does_not_overwrite_and_policy_steers_sending`), drive
  deferral (`a_drive_waits_while_the_response_is_still_delivering`). The
  scripted transport gained paced bodies (`ScriptResponse::ump_paced_open`).
- `crates/sabr/src/stream_tests.rs`:
  `a_requested_format_is_pinned_on_the_next_request`,
  `a_waiter_woken_early_keeps_yielding_until_its_segment_arrives` (fails with
  Timeout on the old spinning waiter); four drive tests wait 1 s (longer than
  the 500 ms drive quiet window).
- `crates/sabr/src/transport_tests.rs`:
  `idle_timeout_wakes_a_waiting_reader_by_itself` (paused clock; the error
  must come at the 30 s idle mark, not at the outer timeout).
- `net_sabr_http_end_to_end`: passes live (MacBook VM, cross-built) with
  `RENARD_SABR_PLAYER_CLIENT=mweb` and `=desktop`.

## yt-patch-1 (12-06)
- vendored rustypipe `client::tests`: six offline per-call-credential
  tests (rustypipe patch 11). Run them from `vendor/rustypipe` with
  `cargo test --lib --target-dir ../../target/vendor-rp -- per_call
  client_wide user_auth_cookie_debug`, then `git checkout Cargo.lock`
  there (the standalone build rewrites the vendor lock file) and delete
  any `src/serializer/snapshots/*.snap.new`.
- The full vendor `--lib` run has 156 pre-existing failures (129 are
  missing upstream fixture files the vendored copy does not ship); the
  set is identical with and without patch 11.

## yt-auth-1 (12-06)
- `crates/model/src/credentials_tests.rs`: blank cookies rejected, value
  kept verbatim, `Debug` never shows it.
- `crates/extractor/src/cached_extractor/tests/credentials.rs`: signed-in
  reads neither use nor fill the shared cache; they pass through an `Arc`;
  an extractor without support refuses (`CredentialsUnsupported`) without
  fetching.
- `crates/extractor/src/rate_limited_extractor/tests/credentials.rs`: a
  rejected cookie is not a throttle and never opens the shared breaker; an
  open breaker fails signed-in reads fast.
- `rusty_pipe_extractor.rs` tests: login rejections map to
  `CredentialsRejected`; the signed-in client list holds browser clients
  only. `api_error.rs`: both new variants map to generic bodies.
- No live test: it would need a real account cookie (owner-provided, in
  yt-auth-3).

## yt-auth-2 (12-06)
- `crates/db/src/youtube_accounts_tests.rs` (database, `#[ignore]`d like
  the rest): store/read back, tests recorded and cleared by a new cookie,
  no plaintext in the row, no opening under another key or in another
  user's row, idempotent delete + user cascade, the CHECK constraint;
  plus an offline round trip of the result values.
- `crates/db/src/token_crypto_tests.rs`: a bound envelope opens only with
  its context; the YouTube and Twitch sub-keys differ.
- Cloud-session gotcha: the sandbox kills the throwaway Postgres between
  commands now and then (log shows crash recovery). Restart it before
  every database run (`pg_isready` first); the owner allows running the
  database suites on the MacBook VM instead if this gets in the way.

## yt-auth-3a (12-06)
- `crates/api/src/youtube_cookie_input_tests.rs`: header and cookies.txt
  normalization (youtube.com rows only, expired rows skipped), missing
  sign-in cookies named without values, expired sign-in cookies, refusals
  (empty, too large, malformed lines).
- `crates/api/src/x_youtube_cookies_tests.rs`: test-verdict
  classification, the once-a-minute-per-user clock, status JSON shape.
- `crates/server/tests/youtube_cookie_routes.rs`: no database → 404; no
  secret → 503 and not advertised; store / status / remove (values never
  echoed, `/config` advertises `youtubeCookies`); test verdicts recorded,
  429 + Retry-After within the minute, per-user slots, a new cookie clears
  the verdict; API keys refused. The shared `StubExtractor` answers
  signed-in fetches by its fake `SAPISID` value.
- `crates/api/src/extensions.rs`: `youtubeCookies` needs a database and a
  key.

## yt-auth-3b (12-06)
- `crates/web/src/youtube_cookies_tests.rs`: the section without cookies
  (warning, paste form only), with cookies (status, verdict text, test /
  remove / replace), notices and the outage line.
- `crates/server/tests/web_youtube_cookie_routes.rs`: hidden without a
  secret; paste refused with the reason (no value echoed), a cookies.txt
  paste stored (value never on the page), test → working then "wait",
  remove; cross-site and wrong-CSRF posts refused.
- Browser smoke (CSS changed): all 11 checks ok. Note: the smoke test is
  NOT `#[ignore]`d — run it as
  `cargo test -p server --test browser_smoke net_browser_ui_smoke`
  (AGENTS.md's `-- --ignored` form filters it out).

## yt-auth-4 (12-06)
- `crates/extractor/src/extract_error_tests.rs`: guest-wall phrases vs
  other refusals ("page needs to be reloaded", "both", private).
- `crates/extractor/src/resolved_cookies_tests.rs`: reuse until expiry,
  exact-cookie matching, the size cap.
- `rusty_pipe_extractor.rs` tests: `signed_in_fetches_use_a_browser_client`.
- `crates/api/src/sabr_serve_signed_in_tests.rs`: the SABR open retries
  signed in only on a guest wall, only with credentials, exactly once.
- `crates/server/tests/web_youtube_cookie_routes.rs`
  `a_walled_video_is_retried_as_the_signed_in_viewer`: anonymous and
  cookie-less viewers get no retry; a web-session viewer with stored
  cookies gets exactly one signed-in fetch. The shared `StubExtractor`
  age-walls `ageWalled01` and counts its signed-in fetches.
- Not covered offline: a real signed-in SABR session (needs the owner's
  throwaway-account cookies).

## SABR browser run + solver cache (12-06)
- `tests/browser/sabr_watch.cjs <base> [videoId]`: plays `/ui/watch` and
  requires `/x/dash` with `/proxy/sabr/` URLs, segments served, playback
  past 3 s, a seek to 100 s that resumes and carries on past 115 s; prints
  JSON lines, exit 1 on failure. Needs a server with `[proxy.sabr] prefer =
  true` + botguard and an egress IP googlevideo accepts (the MacBook VM:
  Playwright 1.x headless shell, plus libatk/libXdamage/libatspi unpacked
  from Ubuntu arm64 .debs into a local LD_LIBRARY_PATH — no root there).
  Passed for mweb and desktop, 2026-12-06.
- `sabr_manifest_tests.rs`: golden manifest with `<Initialization>` +
  `<SegmentTimeline>`; `segment_lists_use_standard_dash_children`;
  `the_timeline_folds_runs_and_counts_every_segment`.
- `session_tests.rs`: `seeks_that_abandon_silent_responses_do_not_end_the_session`
  (fails with the old counting), `empty_answers_park_the_driver_until_the_consumer_steers`;
  `keep_existing_does_not_overwrite_and_policy_steers_sending` now closes
  the parked session itself.
- vendored rustypipe: `t_shared_deobfuscator_is_reused_per_player`.
- `net_sabr_http.rs` reads the init URL from `<Initialization sourceURL>`.

## SABR ladder (sabr-ladder-1, 12-19)
- `tests/browser/sabr_quality.cjs <base> [videoId]`: plays, turns ABR off,
  takes one variant per height (the playing audio codec, video codecs may
  mix), switches to the top, the bottom and the top again (each switch
  needs the new `videoHeight` and 5 s more playback), then seeks to 150 s
  on the top rung. Shaka `error` events are logged to the console (the web
  player drops Shaka on any of them). JSON lines, exit 1 on failure.
- `crates/server/tests/browser_sabr.rs` `net_sabr_browser_ladder`
  (ignored, network + browser): spawns the binary with `[proxy.sabr]
  prefer = true` (botguard + mweb when `RENARD_BOTGUARD_BIN` is set,
  else IOS) and runs `sabr_watch.cjs` and `sabr_quality.cjs` on
  dQw4w9WgXcQ.
- `stream_tests.rs`: seeded init + index (`seeded_init_and_index_describe_a_format_without_a_push`),
  `readiness_follows_the_session`, drives behind the frontier re-post from
  the demanded segment, a fresh format behind the frontier seeks.
- `session_tests.rs`: `a_seek_applies_to_one_request_only` (failed with the
  old loop top: 5000 on every request), `a_drive_target_wakes_a_parked_driver_at_that_position`,
  `a_seek_interrupts_a_request_still_waiting_for_its_headers` (new
  `ScriptResponse::held`), `a_seek_during_a_backoff_is_applied` (failed
  before the fix: the request after the backoff went out at 4000),
  `network_failures_are_retried_and_http_statuses_are_not`,
  `network_retries_are_bounded` (new `ScriptResponse::failed`).
- `sabr_manifest_tests.rs`: one AdaptationSet per container, nominal bandwidth.
- `sabr_index_seed_tests.rs`: seed selection and `seed_urls`.
- `sabr_serve_tests.rs`: `the_requested_ladder_keeps_every_height_over_the_cap`.
- `crates/server/tests/sabr_open_detached.rs`: a manifest request dropped
  mid-open leaves its open running; the retry reuses it (one fresh fetch;
  two before the fix).
- `sabr_watch.cjs` reports requested-but-unanswered manifests and the
  page state when playback never starts; `browser_sabr.rs` keeps the
  server log in its temp dir (path printed).

## clips-1 (12-06)
- `crates/extractor/tests/live_clips.rs` (network): upstream's test clip
  resolves to `9bBRJM7ZaaU`; an unknown clip is `NotFound`.
- `crates/server/tests/clips_routes.rs`: `{"videoId"}` + `public,
  max-age=31536000, immutable`; unknown 404 (no cache header); malformed id
  400. `youtube_url_routes.rs`: `/clip/<id>` → 303 `/ui/watch?v=…`, unknown
  and malformed → 404. `clips.rs` unit test: id validation. The shared
  `StubExtractor` resolves `STUB_CLIP`.

## web-playlists-1 (12-06)
- `crates/web/src/user_playlists_tests.rs`: local-id shape (hyphenated UUID
  only), list page empty/with playlists + notice, save form without/with
  playlists (escaped names), local page for visitors (no owner forms) and
  owners (edit/delete/remove forms), empty-playlist hint.
- `crates/server/tests/web_user_playlist_routes.rs` (DB): signed-out
  redirect and no save form; create/list/empty-name; origin + CSRF refusals;
  save from the watch page (htmx fragment, plain 303), rename, stale remove
  refused, remove, delete needs confirmation then 404; another user sees
  the playlist but cannot change it; malformed id on an owner form → 404.

## youtube-chat-2 (12-06)
- `crates/server/tests/chat_routes.rs`: YouTube SSE with a fake connector
  (emoji URL proxied, foreign URL dropped), video-id keys (400 otherwise),
  `/config` lists `youtube-chat`; `net_youtube_chat_route_relays_a_live_chat`
  (finds a live video by search, self-skips when none opens).
- `watch_tests.rs`: live videos get the chat panel, recorded ones none.
- sources `parse.rs`: standard emoji stay glyphs; custom emoji keep their
  allowlisted image (`custom_emoji_keep_their_allowlisted_image`).

## twitch-send-2 (12-06)
- `crates/web/src/twitch_link_tests.rs`: activation links stay on Twitch,
  section states (unlinked, linked, pending, unreadable), send box for
  linked/unlinked viewers.
- `crates/server/tests/web_twitch_link_routes.rs` (DB, fake sender): no
  section without a sender; link → code (device code never shown) → check
  pending → linked → link used up; another user's link refused; unlink;
  send box only for signed-in linked viewers; htmx/plain sends, empty text
  and missing CSRF refused before Twitch; relink outcome explained.

## transcript-1 (12-06)
- api `transcript_tests.rs`: json3 parsing (collapsed whitespace, empty
  events dropped, sorted), `fmt` replacement, track choice rules.
- `crates/server/tests/transcript_routes.rs`: 400/404/404 with the stub;
  `net_transcript_reads_a_real_caption_track` (live, English track).
- web `transcript_tests.rs` + `watch_tests.rs`: slot, seek links, language
  links, message; slot only on captioned non-live videos.
- Browser smoke `transcript_seek`: lines load in place, a click seeks the
  playing video without changing the URL.

## audio-download-1 (12-06)
- api `audio_download_tests.rs`: stream choice (AAC first, original over
  dubbed, itag exact, unusable skipped), extensions, safe file names,
  disposition names, range parsing, piece cover, googlevideo-only hosts.
- `crates/server/tests/audio_download_routes.rs`: 400 (id, itag), 404
  (unknown video, no audio); `net_audio_download_resumes_a_range`,
  `net_audio_download_sends_the_whole_file`.
- `watch_tests.rs`: the link only for recorded videos with audio streams.

## sub-groups-1 (12-06)
- web `sub_groups_tests.rs`: id narrowing, chooser (none without groups,
  active mark, other options kept), groups page, group page checklist
  (checked members, YouTube only, sorted); `feed_filter_tests.rs`: `sgroup`
  parsing and every feed link keeps it; `feed.rs`: no "seen" for a group.
- `crates/server/tests/web_sub_groups_routes.rs` (DB): sign-in redirect;
  create (empty title refused), checklist save ignoring unfollowed ids, the
  `/v1` rows match, feed chooser and `?sgroup=`, rename, confirmed delete;
  other users' groups 404 and ignored in the feed; CSRF.

## browser-signed-in-1 (12-07)
- `crates/server/tests/browser_signed_in.rs` → `tests/browser/signed_in_check.cjs`
  (`net_browser_signed_in_flows`, needs the test DB + the browser runner):
  serves the app in-process (test DB, stub extractor), signs in through the
  form, then `save_to_playlist` (create-and-save on the watch page, swapped
  in place under the real CSP, URL unchanged), `playlist_page` (list → page
  with the video and the owner's remove form), `subscription_group` (create
  → group page). Run it with
  `cargo test -p server --test browser_signed_in -- --ignored`.

## twitch-adfree-1 (12-07)
- db `twitch_sessions_tests.rs`: store/read/replace/remove, no plaintext in
  the row, no opening under another key or in another row, user cascade;
  `token_crypto_tests.rs`: the session sub-key is separate.
- sources `twitch/tests.rs`: `playback_as` sends `Authorization: OAuth` on
  the token request only (not to usher, not anonymously), a refused token
  is `SESSION_REJECTED`, `session_login` (login / null / 401 / 429).
- api `twitch_sessions_tests.rs`: token found in the usual pastes, other
  text refused. web `twitch_adfree_tests.rs`: section states.
- `crates/server/tests/web_twitch_adfree_routes.rs` (DB, Twitch stub):
  section only with a key; bad input never reaches Twitch, refused tokens
  are not stored, the token is never echoed; playback with the viewer's
  own token only (anonymous for visitors and other users), anonymous
  fallback after a refusal, removal.

## rich-text-1 (12-07)
- web `rich_text_tests.rs`: breaks and entities, styling dropped, own-video
  timestamp seeks in place, YouTube links stay on the site, external links
  safe in a new tab, javascript:/data: links become text, hostile markup
  inert, bare timestamps (bounds, invalid forms, past the end), plain text.
- `watch_tests.rs` `comment_item_renders_marks_and_escapes_text`: now
  expects the comment HTML read (styling dropped) and escaped entities.
- `crates/server/tests/live_watch_rich_text.rs`
  (`net_watch_description_renders_breaks_and_links`).

## youtube-chat-3 (12-07)
- sources `parse.rs`: replay offsets kept, items outside an envelope
  dropped, seek token; `client.rs`: replay tokens only from replay
  renderers; `net_youtube_chat_replay_pages_seek_and_continue` (live).
- api `youtube_replay_tests.rs`: `offsetSeconds`, messages only, cursor
  shape. `chat_routes.rs`: bad id/offset/cursor 400;
  `net_youtube_chat_replay_route_pages` (live, self-skipping).
- `watch_tests.rs`: finished streams get the replay panel, live ones the
  live panel.

## player-extras-1 (12-07)
- `watch_tests.rs`: the extras row is rendered hidden with its script;
  `assets_tests.rs`: the player-extras hash.
- Browser smoke `player_extras`: mounts, audio-only sets the slot class
  (fix-audio-only-video: Shaka reloads with no video track, the element
  decodes no picture, the bar keeps a height), the sleep timer status,
  both switched off again (video tracks back, still playing from where
  it was).

## player-extras-2 (12-07)
- Browser smoke `player_extras`: a seek shows the storyboard frame (160×90
  on the smoke video); `transcript_seek`: the video is still in
  `#player-slot` after the fragment swap (the ui.js regression).

## player-extras-3 (12-07)
- `watch_tests.rs`: loud videos get `data-loudness-db` and the toggle,
  quiet ones and unknown loudness do not.
- Browser smoke `player_extras`: normalisation on sets the gain to
  10^(-dB/20), off restores 1, playback continues.

## admin-metrics-1 (12-07)
- db `instance_counts_tests.rs`; api `admin_tests.rs` (JSON names, RSS on
  Linux); web `admin_tests.rs` (sizes, uptimes, page with/without counts).
- `crates/server/tests/admin_routes.rs` (DB): visitors redirected / 404,
  plain accounts 404 (cookie and bearer) and no Settings link, admins get
  the page, the JSON (bearer and cookie, `counts.users`) and the link.

## feed-thumb-fallback (12-29)
- `api/src/x_feed.rs` `only_a_youtube_video_gets_a_thumbnail_fallback`.
- `server/tests/x_feed_routes.rs` (DB) `x_feed_items_carry_a_signed_hqdefault_fallback`
  (`/x/feed` and `/x/feed/items`; the proxy's qhash check accepts it).

## sabr-end-log (12-29)
- `api/src/sabr_proxy_tests.rs` `a_stream_end_names_its_kind_but_never_reqwest_text`.
- `api/src/sabr_serve_tests.rs` `a_stream_end_is_logged_once`.
- `server/src/logging_tests.rs` `a_sabr_segment_502_is_info_and_other_failures_warn`.

## x-streams-viewer (12-29)
- `server/tests/web_youtube_cookie_routes.rs` (DB) `an_api_key_plays_as_its_user`
  also asks `/x/streams/youtube/{id}`.
- `server/tests/sabr_routes.rs` `a_muxed_link_alone_gets_the_dash_url`.

## key-viewer (12-28)
- `server/tests/web_youtube_cookie_routes.rs` (DB) `an_api_key_plays_as_its_user`.

## web-resume (12-27)
- `web/src/watch_tests.rs` `a_stored_position_becomes_data_resume`,
  `no_data_resume_without_history`, `a_stored_position_resumes_by_the_app_rules`.
- `server/tests/web_history_routes.rs` (DB)
  `watch_page_resumes_at_the_position_another_device_stored`.
- Browser smoke j2 `server_resume` (with a login: after `history_write`,
  the browser's own position removed, the player starts at `data-resume`).

## fix-plain-404 (12-27)
- `api/src/dash_manifest_tests.rs` `a_muxed_link_alone_is_no_plain_manifest`.

## signed-in-smoke (12-27)
- `server/tests/browser_smoke_signed_in.rs` `net_browser_ui_smoke_signed_in`
  (`ui_smoke.cjs --signed-in`: check `signed_in`, signed-in paths of
  `player_prefs` and `watch_reports_sent`).
- `server/tests/live_signin.rs` `net_signin_collaboration_video_names_its_uploader`.

## fork-audit (12-27)
- `sabr/src/transport_tests.rs` `only_googlevideo_urls_are_sabr_urls`,
  `the_transport_refuses_other_hosts`.
- `api/src/hls.rs` `only_allowed_upstream_hosts_are_fetched`.

## sabr-hold (12-27)
- `server/tests/sabr_routes.rs` `the_hold_route_tells_the_wait_left`.
- Browser smoke f7 `hold_note_shown` (made-up hold answer, delayed
  manifest).

## sabr-start (12-27)
- `api/src/dash_manifest_wait_tests.rs`
  `the_drive_asks_for_the_first_listed_segment`; the ticket test also
  checks the announced wait is kept for the slow-start note.
- `live_signin` SABR checks ask for segment 1.

## yt-get-watch (12-27)
- `extractor/src/rusty_pipe_extractor.rs`
  `the_get_watch_body_is_laid_out_like_the_browsers`: the signed-in
  fetch's body matches the browser capture's fields and order. The answer
  mapping is checked live (signed-in network tests, the cookie test).

## rustypipe-fork (12-27)
- `the_get_watch_body_is_laid_out_like_the_browsers` expects the home page
  as `referer`: the capture has it, the old value was wrong.
- rustypipe's own tests run in the fork's repository. The notes above on
  running them from `vendor/rustypipe` are history.

## yt-watch-reports (12-27)
- `api/src/watch_reports_tests.rs`: guest streams report nothing; the
  first play sends the playback report once with the answer's nonce; the
  page's schedule (10, 20, 30, 54, 94, 134); a report's range and next
  time; pause and resume at once (and nothing while paused); a seek splits
  the ranges; the end is final and a replay starts over; another viewer
  cannot report; bad positions are cleaned and `Debug` hides the URL.
- `server/tests/web_youtube_cookie_routes.rs`
  `a_signed_in_viewer_reports_watching`: no report before a signed-in
  fetch; the signed-in page carries `data-watch-reports` and no report URL;
  cross-site and Origin-less cookie posts are 403; a play sends one report
  to the offered URL as the viewer's account.
- `web/src/watch_tests.rs`: only a signed-in page asks for reports.
- `tests/browser/ui_smoke.cjs` f6 `watch_reports_sent`: no events from a
  guest page; play, tick, seek (with `from`) and pause from a signed-in one
  (answered in the browser, never sent on). Batch run only (plays a video).

## fix-config-and-loops (12-27)
- `server/src/server_config.rs`: zero limits and a zero check rate are
  refused (and accepted with the feature off).
- `server/src/flag_check_loop_tests.rs`: a low rate spreads its rounds out;
  the hourly total never exceeds the setting below 60.
- `db/src/youtube_live_tests.rs`: the watch list keeps live channels first.
- `proxy/src/image_cache_tests.rs`: a cache hit carries the CORS headers.
- `api/src/inbound_limit_tests.rs`: every upstream search route takes the
  search limit.

## fix-account-pause (12-27)
- `api/src/account_refusal_tests.rs`: only the bare "unavailable" refusal
  counts; two videos within the window pause the account, the same video
  twice, a refusal outside the window or after a success do not.
- `api/src/viewer_streams_tests.rs`: after a kept refusal no second
  signed-in request; its lasting refusal is the answer.
- `tests/browser/ui_smoke.cjs` `lasting_refusal_not_retried` (a "private"
  `/streams` answer is asked once, a plain 500 four times) and
  `error_page_shown` (a boosted click on a failing page shows it), both
  YouTube-free. The first passed in a smoke run; the second was checked
  with the same steps in a local script (old ui.js: nothing happens), and
  runs in the smoke with the next batch.

## fix-web-ui (12-26)
- `server/tests/web_subscriptions_routes.rs`: a Twitch follow is removed by
  its unsubscribe form; a Twitch id cannot subscribe, a YouTube id with
  `service=twitch` is refused.
- `tests/browser/ui_smoke.cjs` `volume_rate_saved`: volume and speed set
  on the Shaka player survive a reload.
- `web/src/rich_text_tests.rs`: channel links never open the JSON API.

## fix-playback (12-26)
- `sabr/src/stream_tests.rs`: two concurrent replacements of an ended
  session open one stream.
- `api/src/sabr_serve_tests.rs`: an ended session is not reused.
- `api/src/sabr_index_seed_tests.rs`: a slow seed fetch leaves out only
  itself (paused tokio clock).
- `model/src/streams.rs`, `server/tests/sabr_routes.rs`: formats with an
  empty URL are not plain links; such an answer is SABR-only.
- `web/src/watch_tests.rs`: the "Download audio" link needs an audio
  format with a URL.
- `server/tests/web_youtube_cookie_routes.rs`: a walled manifest falls back
  to the signed-in plain links.
- `sabr_manifest_tests.rs` fixtures carry URLs (a URL-less format offers
  nothing plain).

## fix-pause-resume (12-26)
- `tests/browser/ui_smoke.cjs` `stream_recovery`: segment requests
  (`/proxy/videoplayback`, `/proxy/sabr/`) are refused with the 404 of a
  dropped session. A few refusals: playback recovers at the seek position
  and keeps playing. All refused: the Retry message appears, `rp:pos:<id>`
  keeps the position, and Retry resumes there.

## fix-guest-cutoff (12-26)
- `rate_limited_extractor/tests/misc.rs`: throttle detection now takes the
  refusals in the shape `map_error` produces (the old input was rustypipe's
  own error, which never reaches the rate layer); `ThrottleScope` per error.
- `rate_limited_extractor/tests/credentials.rs`: a guest bot check stops
  guests for the backoff but not a signed-in fetch; a signed-in bot check
  opens nothing.
- `extract_error_tests.rs`: the cutoff is a guest refusal; resolve errors
  keep throttling apart from not-found.
- `cached_extractor/link_expiry_tests.rs`, `persistent_tests.rs`: dead
  links are fetched again, never served from a row or the error fallback.
- `server/tests/web_youtube_cookie_routes.rs`: with the guest cutoff open, a
  viewer with stored cookies still gets `/streams` and the watch page.

## decisions-f2 (12-30)
- `api/src/player_handoff_tests.rs`: the watch page's answer is taken once
  by the same viewer, never by another viewer or for another video,
  expires after 60 s, stays bounded, and is dropped on `forget`.
- `server/tests/web_youtube_cookie_routes.rs`
  `the_watch_page_hands_its_answer_to_the_same_viewers_manifest`: the
  stub's signed-in fetch count shows alice's manifest asks no second time,
  while a guest gets the refusal and bob is fetched as himself.
- `api/src/sabr_manifest_output_tests.rs`: the SABR MPD equals the golden
  `api/tests/fixtures/sabr_manifest_golden.mpd` (made by the builder before
  the signer); every URL of a 30,000-URL manifest equals the old per-URL
  recipe (kept in the test), with and without qhash; the build-placement
  estimate; a printed timing (`timing_of_a_full_size_manifest`).
- `api/src/sabr_url_signer_tests.rs`: the signer against the old recipe
  over odd bases, sids (one with `/range/`), media, itags and secrets.
- `proxy/src/query_hash.rs`: `PrefixedQueryHash` equals `query_hash` for
  `/range/` markers in the tail, across the split and in the prefix.

## decisions-d (12-30)
- `rate_limited_extractor/tests/circuit.rs`: a call queued behind the
  concurrency cap when another call's 429 opens the cutoff fails with
  `Throttled` and never reaches the inner extractor (the breaker is checked
  again after the semaphore and the rate limiter).
- `sabr/src/stream_tests.rs`: guest keys together hold at most
  `max_guest_streams`; past it `TooManyStreams`, members use the rest.
- api `client_slots_tests.rs`: per-client slot caps, a dropped slot comes
  back. `download_pump_tests.rs` (paused time): a reader that takes nothing
  for 60 s loses the download and its slot; a finished, failed or dropped
  body frees it. `audio_download_tests.rs`: a busy client address gets 429
  before anything is fetched. `inbound_limit_tests.rs`: the no-account feed
  paths and their burst.
- `server/tests/inbound_limits.rs`: the three no-account feed routes share
  a burst of 6, then 429 + `Retry-After`; general quota untouched.
- `server/tests/chat_routes.rs`: four chat streams per client (Twitch and
  YouTube together), the fifth 429, a closed one frees its slot.

## fix-resume-refetch (12-31)
- `api/src/kept_answers_tests.rs`: a signed-in answer is reused by the
  same viewer for the same video after a long pause, never by another
  viewer or for another video; not past 3 h, nor when any link dies
  within 10 min, nor without an expiring link; bounded; `drop_answer`
  and `forget` remove only what they name.
- `server/tests/web_youtube_cookie_routes.rs`
  `a_resumed_video_reuses_the_viewers_earlier_answer`: two more manifests
  and a `/streams` of alice after her first manifest ask the stub no
  second time; a guest gets the refusal, bob is fetched as himself.
